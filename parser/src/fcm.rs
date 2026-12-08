use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use worker::{
    Cache, D1Database, Date, Env, Fetch, Headers, Method, Request, RequestInit, Response,
    console_error, console_warn,
};

use crate::models::LiveSnapshotPayload;

pub const GLOBAL_FCM_TOPIC: &str = "gymn19_all";
const MAX_PER_CLASS_TOPICS: usize = 10;
const OAUTH_TOKEN_CACHE_KEY: &str = "https://gymn19-cache.internal/fcm-oauth-token";
const OAUTH_TOKEN_TTL_SECS: u32 = 3_000; // 50 minutes
const GOOGLE_OAUTH_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const FCM_SCOPE: &str = "https://www.googleapis.com/auth/firebase.messaging";

const READ_LIVE_STATE_SQL: &str = "SELECT rev, payload_json FROM live_state WHERE id = 1";
const UPSERT_LIVE_STATE_SQL: &str = "INSERT INTO live_state (id, rev, payload_json, updated_at) \
     VALUES (1, ?1, ?2, ?3) \
     ON CONFLICT(id) DO UPDATE SET \
       rev = excluded.rev, \
       payload_json = excluded.payload_json, \
       updated_at = excluded.updated_at";

#[derive(Debug, Clone, Deserialize)]
pub struct LiveStateRow {
    pub rev: String,
    pub payload_json: String,
}

pub async fn read_live_state(db: &D1Database) -> worker::Result<Option<LiveStateRow>> {
    db.prepare(READ_LIVE_STATE_SQL)
        .first::<LiveStateRow>(None)
        .await
}

pub async fn upsert_live_state(
    db: &D1Database,
    rev: &str,
    payload_json: &str,
    updated_at: &str,
) -> worker::Result<()> {
    db.prepare(UPSERT_LIVE_STATE_SQL)
        .bind(&[rev.into(), payload_json.into(), updated_at.into()])?
        .run()
        .await?;
    Ok(())
}

fn collapse_class_name(raw: &str) -> String {
    raw.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Deterministic ASCII FCM topic name for a class: `cls_<lowercase_utf8_hex>`.
pub fn class_to_fcm_topic(class_name: &str) -> String {
    let normalized = collapse_class_name(class_name);
    let mut out = String::with_capacity(4 + normalized.len() * 2);
    out.push_str("cls_");
    for b in normalized.as_bytes() {
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

/// Computes the first 8 lowercase hex characters of SHA-256 over canonical JSON.
pub fn compute_live_rev(canonical_json: &str) -> String {
    let digest = Sha256::digest(canonical_json.as_bytes());
    let mut out = String::with_capacity(8);
    for b in digest.iter().take(4) {
        let _ = write!(&mut out, "{:02x}", b);
    }
    out
}

fn normalize_topic_class(raw: &str) -> Option<String> {
    let normalized = collapse_class_name(raw);
    if normalized.is_empty() {
        None
    } else {
        Some(normalized)
    }
}

fn collect_class_signatures(payload: &LiveSnapshotPayload) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for sub in &payload.substitutions.substitutions {
        let sig = serde_json::to_string(sub).unwrap_or_default();
        let mut classes: BTreeSet<String> = BTreeSet::new();
        for c in &sub.class_names {
            if let Some(norm) = normalize_topic_class(c) {
                classes.insert(norm);
            }
        }
        if let Some(c) = sub.class_name.as_deref().and_then(normalize_topic_class) {
            classes.insert(c);
        }
        for gm in &sub.group_moves {
            for c in &gm.class_names {
                if let Some(norm) = normalize_topic_class(c) {
                    classes.insert(norm);
                }
            }
        }
        for c in classes {
            map.entry(c).or_default().push(format!("sub:{}", sig));
        }
    }

    for rel in &payload.releases.releases {
        if let Some(c) = normalize_topic_class(&rel.class_name) {
            let sig = serde_json::to_string(rel).unwrap_or_default();
            map.entry(c).or_default().push(format!("rel:{}", sig));
        }
    }

    for res in &payload.reservations.reservations {
        for mv in &res.moves {
            if mv.has_action() {
                continue;
            }
            if let Some(ref names) = mv.class_names {
                let sig = format!(
                    "res:{}:{}:{}",
                    res.date,
                    res.title,
                    serde_json::to_string(mv).unwrap_or_default()
                );
                for c in names {
                    if let Some(norm) = normalize_topic_class(c) {
                        map.entry(norm).or_default().push(sig.clone());
                    }
                }
            }
        }
    }

    for list in map.values_mut() {
        list.sort();
    }
    map
}

/// Computes target FCM topics between `old` and `new` live snapshots.
pub fn compute_push_topics(old: &LiveSnapshotPayload, new: &LiveSnapshotPayload) -> Vec<String> {
    if old == new {
        return Vec::new();
    }

    if old.bells != new.bells {
        return vec![GLOBAL_FCM_TOPIC.to_string()];
    }

    let old_map = collect_class_signatures(old);
    let new_map = collect_class_signatures(new);

    let mut all_classes: BTreeSet<&str> = BTreeSet::new();
    for k in old_map.keys() {
        all_classes.insert(k.as_str());
    }
    for k in new_map.keys() {
        all_classes.insert(k.as_str());
    }

    let mut affected: BTreeSet<String> = BTreeSet::new();
    for cls in all_classes {
        if old_map.get(cls) != new_map.get(cls) {
            affected.insert(cls.to_string());
        }
    }

    if affected.is_empty() || affected.len() > MAX_PER_CLASS_TOPICS {
        return vec![GLOBAL_FCM_TOPIC.to_string()];
    }

    affected
        .into_iter()
        .map(|c| class_to_fcm_topic(&c))
        .collect()
}

/// Normalizes a PEM-encoded PKCS#8 private key (supporting `\n`, `\r\n`, and escaped `\\n`)
/// and decodes its DER bytes.
pub fn parse_pkcs8_pem(raw: &str) -> std::result::Result<Vec<u8>, String> {
    let normalized = raw
        .replace("\\r\\n", "\n")
        .replace("\\n", "\n")
        .replace('\r', "");

    const BEGIN: &str = "-----BEGIN PRIVATE KEY-----";
    const END: &str = "-----END PRIVATE KEY-----";

    let body = if let Some(start) = normalized.find(BEGIN) {
        let after_begin = &normalized[start + BEGIN.len()..];
        let Some(end) = after_begin.find(END) else {
            return Err("Missing PEM footer in FCM_PRIVATE_KEY".to_string());
        };
        &after_begin[..end]
    } else {
        normalized.as_str()
    };

    let b64: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    if b64.is_empty() {
        return Err("Empty PEM body in FCM_PRIVATE_KEY".to_string());
    }

    STANDARD
        .decode(&b64)
        .map_err(|e| format!("Invalid Base64 in FCM_PRIVATE_KEY: {}", e))
}

struct FcmConfig {
    project_id: String,
    client_email: String,
    private_key_pem: String,
}

impl FcmConfig {
    fn from_env(env: &Env) -> Option<Self> {
        let project_id = env
            .secret("FCM_PROJECT_ID")
            .ok()
            .map(|s| s.to_string().trim().to_string())
            .filter(|s| !s.is_empty())?;
        let client_email = env
            .secret("FCM_CLIENT_EMAIL")
            .ok()
            .map(|s| s.to_string().trim().to_string())
            .filter(|s| !s.is_empty())?;
        let private_key_pem = env
            .secret("FCM_PRIVATE_KEY")
            .ok()
            .map(|s| s.to_string().trim().to_string())
            .filter(|s| !s.is_empty())?;

        Some(Self {
            project_id,
            client_email,
            private_key_pem,
        })
    }
}

#[derive(Serialize)]
struct JwtHeader<'a> {
    alg: &'a str,
    typ: &'a str,
}

#[derive(Serialize)]
struct JwtClaims<'a> {
    iss: &'a str,
    scope: &'a str,
    aud: &'a str,
    iat: u64,
    exp: u64,
}

#[derive(Deserialize)]
struct OAuthTokenResponse {
    access_token: String,
}

#[cfg(target_arch = "wasm32")]
async fn sign_rs256_webcrypto(
    pkcs8_der: &[u8],
    signing_input: &[u8],
) -> std::result::Result<Vec<u8>, String> {
    use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    let global = js_sys::global();
    let crypto = Reflect::get(&global, &JsValue::from_str("crypto"))
        .map_err(|_| "WebCrypto globalThis.crypto unavailable".to_string())?;
    let subtle = Reflect::get(&crypto, &JsValue::from_str("subtle"))
        .map_err(|_| "WebCrypto crypto.subtle unavailable".to_string())?;

    let import_key_fn: Function = Reflect::get(&subtle, &JsValue::from_str("importKey"))
        .map_err(|_| "subtle.importKey missing".to_string())?
        .dyn_into()
        .map_err(|_| "subtle.importKey is not a function".to_string())?;

    let sign_fn: Function = Reflect::get(&subtle, &JsValue::from_str("sign"))
        .map_err(|_| "subtle.sign missing".to_string())?
        .dyn_into()
        .map_err(|_| "subtle.sign is not a function".to_string())?;

    let algo = Object::new();
    Reflect::set(
        &algo,
        &JsValue::from_str("name"),
        &JsValue::from_str("RSASSA-PKCS1-v1_5"),
    )
    .map_err(|_| "Failed setting algorithm name".to_string())?;
    Reflect::set(
        &algo,
        &JsValue::from_str("hash"),
        &JsValue::from_str("SHA-256"),
    )
    .map_err(|_| "Failed setting algorithm hash".to_string())?;

    let key_data = Uint8Array::from(pkcs8_der);
    let usages = Array::of1(&JsValue::from_str("sign"));

    let import_args = Array::new();
    import_args.push(&JsValue::from_str("pkcs8"));
    import_args.push(&key_data.buffer());
    import_args.push(&algo);
    import_args.push(&JsValue::from_bool(false));
    import_args.push(&usages);

    let key_promise: Promise = import_key_fn
        .apply(&subtle, &import_args)
        .map_err(|_| "subtle.importKey call failed".to_string())?
        .dyn_into()
        .map_err(|_| "subtle.importKey did not return a Promise".to_string())?;
    let crypto_key = JsFuture::from(key_promise)
        .await
        .map_err(|_| "subtle.importKey rejected".to_string())?;

    let input_data = Uint8Array::from(signing_input);
    let sign_args = Array::new();
    sign_args.push(&JsValue::from_str("RSASSA-PKCS1-v1_5"));
    sign_args.push(&crypto_key);
    sign_args.push(&input_data.buffer());

    let sig_promise: Promise = sign_fn
        .apply(&subtle, &sign_args)
        .map_err(|_| "subtle.sign call failed".to_string())?
        .dyn_into()
        .map_err(|_| "subtle.sign did not return a Promise".to_string())?;
    let sig_buf = JsFuture::from(sig_promise)
        .await
        .map_err(|_| "subtle.sign rejected".to_string())?;

    Ok(Uint8Array::new(&sig_buf).to_vec())
}

#[cfg(not(target_arch = "wasm32"))]
async fn sign_rs256_webcrypto(
    _pkcs8_der: &[u8],
    _signing_input: &[u8],
) -> std::result::Result<Vec<u8>, String> {
    Err("WebCrypto signing is only available on wasm32".to_string())
}

async fn get_oauth_access_token(
    cfg: &FcmConfig,
    cache: &Cache,
) -> std::result::Result<String, String> {
    if let Ok(Some(mut cached)) = cache.get(OAUTH_TOKEN_CACHE_KEY, true).await
        && let Ok(token) = cached.text().await
    {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }

    let der = parse_pkcs8_pem(&cfg.private_key_pem)?;
    let now_secs = Date::now().as_millis() / 1000;

    let header_json = serde_json::to_vec(&JwtHeader {
        alg: "RS256",
        typ: "JWT",
    })
    .map_err(|e| format!("JWT header serialization failed: {}", e))?;
    let claims_json = serde_json::to_vec(&JwtClaims {
        iss: &cfg.client_email,
        scope: FCM_SCOPE,
        aud: GOOGLE_OAUTH_TOKEN_URL,
        iat: now_secs,
        exp: now_secs.saturating_add(3600),
    })
    .map_err(|e| format!("JWT claims serialization failed: {}", e))?;

    let signing_input = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(&header_json),
        URL_SAFE_NO_PAD.encode(&claims_json)
    );
    let sig = sign_rs256_webcrypto(&der, signing_input.as_bytes()).await?;
    let assertion = format!("{}.{}", signing_input, URL_SAFE_NO_PAD.encode(&sig));

    let body = format!(
        "grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion={}",
        assertion
    );

    let headers = Headers::new();
    headers
        .set("Content-Type", "application/x-www-form-urlencoded")
        .map_err(|e| format!("Header error: {}", e))?;

    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(headers)
        .with_body(Some(body.into()));

    let req = Request::new_with_init(GOOGLE_OAUTH_TOKEN_URL, &init)
        .map_err(|e| format!("OAuth request build failed: {}", e))?;
    let mut resp = Fetch::Request(req)
        .send()
        .await
        .map_err(|e| format!("OAuth fetch failed: {}", e))?;

    let status = resp.status_code();
    let resp_bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("OAuth response read failed: {}", e))?;
    if !(200..300).contains(&status) {
        return Err(format!("OAuth token endpoint returned HTTP {}", status));
    }

    let parsed: OAuthTokenResponse = serde_json::from_slice(&resp_bytes)
        .map_err(|e| format!("OAuth token parse failed: {}", e))?;
    if parsed.access_token.trim().is_empty() {
        return Err("OAuth access_token is empty".to_string());
    }

    if let Ok(mut to_cache) = Response::ok(&parsed.access_token) {
        let _ = to_cache.headers_mut().set(
            "Cache-Control",
            &format!("public, max-age={}", OAUTH_TOKEN_TTL_SECS),
        );
        let _ = cache.put(OAUTH_TOKEN_CACHE_KEY, to_cache).await;
    }

    Ok(parsed.access_token)
}

#[derive(Serialize)]
struct FcmMessageEnvelope<'a> {
    message: FcmMessage<'a>,
}

#[derive(Serialize)]
struct FcmMessage<'a> {
    topic: &'a str,
    android: FcmAndroidConfig<'a>,
    data: FcmDataPayload<'a>,
}

#[derive(Serialize)]
struct FcmAndroidConfig<'a> {
    priority: &'a str,
    ttl: &'a str,
}

#[derive(Serialize)]
struct FcmDataPayload<'a> {
    #[serde(rename = "type")]
    event_type: &'a str,
    rev: &'a str,
}

async fn send_single_topic_push(
    project_id: &str,
    access_token: &str,
    topic: &str,
    rev: &str,
) -> std::result::Result<(), String> {
    let url = format!(
        "https://fcm.googleapis.com/v1/projects/{}/messages:send",
        project_id
    );
    let payload = FcmMessageEnvelope {
        message: FcmMessage {
            topic,
            android: FcmAndroidConfig {
                priority: "HIGH",
                ttl: "600s",
            },
            data: FcmDataPayload {
                event_type: "schedule_changed",
                rev,
            },
        },
    };
    let body = serde_json::to_string(&payload)
        .map_err(|e| format!("FCM payload serialization failed: {}", e))?;

    let headers = Headers::new();
    headers
        .set("Authorization", &format!("Bearer {}", access_token))
        .map_err(|e| format!("Header error: {}", e))?;
    headers
        .set("Content-Type", "application/json; charset=utf-8")
        .map_err(|e| format!("Header error: {}", e))?;

    let mut init = RequestInit::new();
    init.with_method(Method::Post)
        .with_headers(headers)
        .with_body(Some(body.into()));

    let req = Request::new_with_init(&url, &init)
        .map_err(|e| format!("FCM request build failed: {}", e))?;
    let resp = Fetch::Request(req)
        .send()
        .await
        .map_err(|e| format!("FCM fetch failed for topic {}: {}", topic, e))?;

    let status = resp.status_code();
    if !(200..300).contains(&status) {
        return Err(format!("FCM returned HTTP {} for topic {}", status, topic));
    }

    Ok(())
}

/// Sends data-only FCM v1 pushes for the given topics. Gracefully degrades if secrets are unset.
pub async fn send_schedule_changed_pushes(env: &Env, topics: &[String], rev: &str) {
    if topics.is_empty() {
        return;
    }

    let Some(cfg) = FcmConfig::from_env(env) else {
        console_warn!(
            "FCM secrets (FCM_PROJECT_ID / FCM_CLIENT_EMAIL / FCM_PRIVATE_KEY) not configured; skipping push"
        );
        return;
    };

    let cache = Cache::default();
    let access_token = match get_oauth_access_token(&cfg, &cache).await {
        Ok(tok) => tok,
        Err(err) => {
            console_error!("FCM OAuth token error: {}", err);
            return;
        }
    };

    for topic in topics {
        if let Err(err) = send_single_topic_push(&cfg.project_id, &access_token, topic, rev).await {
            console_error!("FCM push error: {}", err);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{BellScheduleResponse, Substitution};

    #[test]
    fn encodes_class_to_fcm_topic_deterministically() {
        assert_eq!(class_to_fcm_topic("9а"), "cls_39d0b0");
        assert_eq!(class_to_fcm_topic("  9А  "), "cls_39d0b0");
        assert_eq!(
            class_to_fcm_topic("10 Матем"),
            class_to_fcm_topic("10 матем")
        );
        assert_eq!(
            class_to_fcm_topic("  10   Матем  "),
            class_to_fcm_topic("10 матем")
        );
    }

    #[test]
    fn parses_pkcs8_pem_with_various_newlines() {
        let sample_bytes = b"sample-der-key-bytes-123456";
        let b64 = STANDARD.encode(sample_bytes);
        let mid = b64.len() / 2;

        let lf = format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n{}\n-----END PRIVATE KEY-----\n",
            &b64[..mid],
            &b64[mid..]
        );
        let crlf = format!(
            "-----BEGIN PRIVATE KEY-----\r\n{}\r\n{}\r\n-----END PRIVATE KEY-----\r\n",
            &b64[..mid],
            &b64[mid..]
        );
        let escaped = format!(
            "-----BEGIN PRIVATE KEY-----\\n{}\\n{}\\n-----END PRIVATE KEY-----",
            &b64[..mid],
            &b64[mid..]
        );

        assert_eq!(parse_pkcs8_pem(&lf).unwrap(), sample_bytes);
        assert_eq!(parse_pkcs8_pem(&crlf).unwrap(), sample_bytes);
        assert_eq!(parse_pkcs8_pem(&escaped).unwrap(), sample_bytes);
        assert!(parse_pkcs8_pem("-----BEGIN PRIVATE KEY-----\nno-footer").is_err());
    }

    #[test]
    fn diffs_live_snapshots_into_targeted_or_global_topics() {
        let base = LiveSnapshotPayload::default();

        // No change -> no topics
        assert!(compute_push_topics(&base, &base).is_empty());

        // 1 class changed -> single cls_<hex> topic
        let mut one_class = base.clone();
        one_class.substitutions.substitutions.push(Substitution {
            date: "2026-12-07".to_string(),
            lesson: 3,
            class_names: vec!["9А".to_string()],
            replacement_type: "teacher".to_string(),
            replacement_teacher: "Иванов И.".to_string(),
            ..Default::default()
        });
        assert_eq!(compute_push_topics(&base, &one_class), vec!["cls_39d0b0"]);

        // > 10 classes changed -> gymn19_all
        let mut many_classes = base.clone();
        for i in 1..=11 {
            many_classes.substitutions.substitutions.push(Substitution {
                date: "2026-12-07".to_string(),
                lesson: 1,
                class_names: vec![format!("{}а", i)],
                replacement_type: "home".to_string(),
                ..Default::default()
            });
        }
        assert_eq!(
            compute_push_topics(&base, &many_classes),
            vec![GLOBAL_FCM_TOPIC]
        );

        // Bell schedule changed -> gymn19_all
        let mut bells_changed = base.clone();
        bells_changed.bells = BellScheduleResponse {
            default: Some("short".to_string()),
            overrides: BTreeMap::new(),
        };
        assert_eq!(
            compute_push_topics(&base, &bells_changed),
            vec![GLOBAL_FCM_TOPIC]
        );
    }
}
