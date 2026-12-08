pub mod fcm;
pub mod merge;
pub mod models;
pub mod parser;
pub mod stats;
pub mod validation;

use std::collections::{BTreeMap, HashMap};
use std::pin::pin;

use chrono::Duration;
use futures_util::StreamExt;
use futures_util::future::{Either, select, try_join_all, try_join4};
use serde::de::DeserializeOwned;
use worker::*;

use crate::fcm::{
    GLOBAL_FCM_TOPIC, compute_live_rev, compute_push_topics, read_live_state,
    send_schedule_changed_pushes, upsert_live_state,
};
use crate::merge::{
    LiveScheduleData, compute_free_rooms, expand_substitutions_with_absences,
    merge_schedule_with_teachers, merge_teacher_schedule, moscow_today, russian_day_name,
};
use crate::models::{
    BadgeResponse, BellScheduleResponse, ClassReleasesResponse, ErrorResponse, LiveSnapshotPayload,
    PingRequest, RoomReservationsResponse, RoomSlot, StatsResponse, SubstitutionsResponse,
    TeacherBaseLesson,
};
use crate::parser::{
    extract_index_pages, find_class_file, normalize_text_key, parse_class_schedule_page,
    parse_classes_index, parse_rooms_pages, parse_teachers_pages,
};
use crate::stats::{query_stats, render_stats_html, upsert_client_ping};
use crate::validation::{
    StatsMetric, free_rooms_cache_key, schedule_cache_key_with_rev, stats_badge_cache_key,
    teacher_cache_key, validate_class_param, validate_date, validate_lesson_param,
    validate_platform, validate_rev_param, validate_stats_metric, validate_teacher_param,
    validate_uuid_v4,
};

const UPSTREAM_BASE: &str = "https://rasp.gymn19.ru";
const HTML_CACHE_TTL_SECS: u32 = 21_600; // 6 hours
const API_CACHE_TTL_SECS: u32 = 600; // 10 minutes
const LIVE_CACHE_TTL_SECS: u32 = 180; // 3 minutes
const STATS_CACHE_TTL_SECS: u32 = 300; // 5 minutes
const PING_SEEN_TTL_SECS: u32 = 86_400; // 24 hours
const MAX_PING_BODY_BYTES: usize = 256;
const MAX_UPSTREAM_BODY_BYTES: usize = 3 * 1024 * 1024; // 3 MiB
const UPSTREAM_TIMEOUT_MS: u64 = 8_000; // 8 seconds
const MAX_INDEX_PAGES: usize = 32;

const UPSTREAM_UNAVAILABLE_MSG: &str = "Upstream schedule service unavailable";
const INTERNAL_DB_ERROR_MSG: &str = "Internal database error";
const INTERNAL_SERVER_ERROR_MSG: &str = "Internal server error";

#[event(fetch)]
async fn main(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    if req.path() == "/api/ping" {
        return match req.method() {
            Method::Post => handle_ping(req, env).await,
            _ => method_not_allowed_response("POST", false),
        };
    }

    let is_head = match req.method() {
        Method::Get => false,
        Method::Head => true,
        Method::Options => return cors_preflight_response(),
        _ => return method_not_allowed_response("GET, HEAD, OPTIONS", true),
    };

    let routed_req = if is_head {
        let url_str = match req.url() {
            Ok(u) => u.to_string(),
            Err(_) => return json_error(400, "Invalid request URL", true),
        };
        Request::new(&url_str, Method::Get)?
    } else {
        req
    };

    let resp = Router::new()
        .get_async("/", handle_stats_html)
        .get_async("/stats", handle_stats_html)
        .get_async("/api/schedule", handle_schedule)
        .get_async("/api/classes", handle_classes)
        .get_async("/api/teachers", handle_teachers)
        .get_async("/api/teacher", handle_teacher)
        .get_async("/api/free-rooms", handle_free_rooms)
        .get_async("/api/stats", handle_stats)
        .get_async("/api/stats/badge", handle_stats_badge)
        .run(routed_req, env)
        .await?;

    if is_head {
        let mut head_resp = Response::empty()?.with_status(resp.status_code());
        for (name, value) in resp.headers().entries() {
            let _ = head_resp.headers_mut().set(&name, &value);
        }
        return Ok(head_resp);
    }

    Ok(resp)
}

#[event(scheduled)]
async fn scheduled(_event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    let (substitutions, releases, bells, reservations) = match fetch_live_data_direct().await {
        Ok(res) => res,
        Err(err) => {
            console_error!("scheduled live fetch error: {}", err);
            return;
        }
    };

    let snapshot = LiveSnapshotPayload {
        substitutions,
        releases,
        bells,
        reservations,
    };

    let canonical_json = match serde_json::to_string(&snapshot) {
        Ok(json) => json,
        Err(e) => {
            console_error!("scheduled snapshot serialization error: {}", e);
            return;
        }
    };

    let new_rev = compute_live_rev(&canonical_json);
    let db = match env.d1("DB") {
        Ok(db) => db,
        Err(e) => {
            console_error!("scheduled D1 binding error: {}", e);
            return;
        }
    };

    let existing = match read_live_state(&db).await {
        Ok(row) => row,
        Err(e) => {
            console_error!("scheduled D1 read_live_state error: {}", e);
            return;
        }
    };

    if let Some(ref prev) = existing
        && prev.rev == new_rev
    {
        return;
    }

    let updated_at = Date::now().to_string();
    if let Err(e) = upsert_live_state(&db, &new_rev, &canonical_json, &updated_at).await {
        console_error!("scheduled D1 upsert_live_state error: {}", e);
        return;
    }

    let Some(prev) = existing else {
        // First run after deploy: baseline stored silently without sending pushes.
        return;
    };

    let topics = match serde_json::from_str::<LiveSnapshotPayload>(&prev.payload_json) {
        Ok(old_payload) => compute_push_topics(&old_payload, &snapshot),
        Err(e) => {
            console_warn!(
                "scheduled previous live_state JSON parse failed ({}); falling back to global topic",
                e
            );
            vec![GLOBAL_FCM_TOPIC.to_string()]
        }
    };

    send_schedule_changed_pushes(&env, &topics, &new_rev).await;
}

async fn handle_classes(_req: Request, _ctx: RouteContext<()>) -> Result<Response> {
    let cache = Cache::default();
    let cache_key = "https://gymn19-cache.internal/api/classes";

    if let Ok(Some(mut cached)) = cache.get(cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        let _ = cached
            .headers_mut()
            .set("X-Content-Type-Options", "nosniff");
        return Ok(cached);
    }

    let index_url = format!("{}/data/classes/index.html", UPSTREAM_BASE);
    let index_html = match fetch_cp1251_cached(&index_url, &cache).await {
        Ok(html) => html,
        Err(err) => {
            console_error!("handle_classes upstream error: {}", err);
            return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
        }
    };

    let entries = parse_classes_index(&index_html);
    let mut classes: Vec<String> = entries.into_iter().flat_map(|e| e.class_names).collect();
    classes.sort_by(|a, b| natural_class_cmp(a, b));
    classes.dedup();

    if classes.is_empty() {
        console_error!("handle_classes parsed empty classes list");
        return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
    }

    let body = match serde_json::to_string(&classes) {
        Ok(json) => json,
        Err(e) => {
            console_error!("handle_classes serialization error: {}", e);
            return json_error(500, INTERNAL_SERVER_ERROR_MSG, true);
        }
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(HTML_CACHE_TTL_SECS), true) {
        let _ = cache.put(cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(HTML_CACHE_TTL_SECS), true)
}

async fn handle_teachers(_req: Request, _ctx: RouteContext<()>) -> Result<Response> {
    let cache = Cache::default();
    let cache_key = "https://gymn19-cache.internal/api/teachers";

    if let Ok(Some(mut cached)) = cache.get(cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        let _ = cached
            .headers_mut()
            .set("X-Content-Type-Options", "nosniff");
        return Ok(cached);
    }

    let teachers_map = match load_teachers_dataset(&cache).await {
        Ok(m) => m,
        Err(err) => {
            console_error!("handle_teachers upstream error: {}", err);
            return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
        }
    };

    let names: Vec<String> = teachers_map.into_keys().collect();
    if names.is_empty() {
        console_error!("handle_teachers parsed empty teachers list");
        return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
    }

    let body = match serde_json::to_string(&names) {
        Ok(json) => json,
        Err(e) => {
            console_error!("handle_teachers serialization error: {}", e);
            return json_error(500, INTERNAL_SERVER_ERROR_MSG, true);
        }
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(HTML_CACHE_TTL_SECS), true) {
        let _ = cache.put(cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(HTML_CACHE_TTL_SECS), true)
}

async fn handle_teacher(req: Request, _ctx: RouteContext<()>) -> Result<Response> {
    let url = match req.url() {
        Ok(u) => u,
        Err(_) => return json_error(400, "Invalid request URL", true),
    };

    let mut name_param: Option<String> = None;
    let mut date_param: Option<String> = None;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "name" => name_param = Some(v.into_owned()),
            "date" => date_param = Some(v.into_owned()),
            _ => {}
        }
    }

    let raw_name = match validate_teacher_param(name_param.as_deref()) {
        Ok(n) => n,
        Err(msg) => return json_error(400, &msg, true),
    };

    let today_msk = moscow_today(Date::now().as_millis() as i64);
    let target_date = match validate_date(date_param.as_deref(), today_msk) {
        Ok(d) => d,
        Err(msg) => return json_error(400, &msg, true),
    };

    let date_str = target_date.to_string();
    let day_name = russian_day_name(target_date);
    let name_key = normalize_text_key(&raw_name);

    let cache = Cache::default();
    let cache_key = teacher_cache_key(&raw_name, target_date);

    if let Ok(Some(mut cached)) = cache.get(&cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        let _ = cached
            .headers_mut()
            .set("X-Content-Type-Options", "nosniff");
        return Ok(cached);
    }

    let teachers_map = match load_teachers_dataset(&cache).await {
        Ok(m) => m,
        Err(err) => {
            console_error!("handle_teacher teachers dataset error: {}", err);
            return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
        }
    };

    let Some((canonical_name, day_map)) = teachers_map
        .iter()
        .find(|(k, _)| normalize_text_key(k) == name_key)
        .map(|(k, v)| (k.clone(), v.clone()))
    else {
        return json_error(404, &format!("Teacher '{}' not found", raw_name), true);
    };

    let rooms_map = match load_rooms_dataset(&cache).await {
        Ok(m) => m,
        Err(err) => {
            console_error!("handle_teacher rooms dataset error: {}", err);
            return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
        }
    };

    let (substitutions, releases, bells, reservations) = match fetch_live_data(&cache).await {
        Ok(res) => res,
        Err(err) => {
            console_error!("handle_teacher live data error: {}", err);
            return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
        }
    };

    let expanded_subs =
        expand_substitutions_with_absences(&date_str, day_name, &substitutions, &teachers_map);

    let base_lessons = if day_name == "Воскресенье" {
        Vec::new()
    } else {
        day_map.get(day_name).cloned().unwrap_or_default()
    };

    let response = merge_teacher_schedule(
        &canonical_name,
        &date_str,
        day_name,
        base_lessons,
        &rooms_map,
        LiveScheduleData {
            substitutions: &expanded_subs,
            releases: &releases,
            bells: &bells,
            reservations: &reservations,
        },
    );

    let body = match serde_json::to_string(&response) {
        Ok(json) => json,
        Err(e) => {
            console_error!("handle_teacher serialization error: {}", e);
            return json_error(500, INTERNAL_SERVER_ERROR_MSG, true);
        }
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(API_CACHE_TTL_SECS), true) {
        let _ = cache.put(&cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(API_CACHE_TTL_SECS), true)
}

async fn handle_free_rooms(req: Request, _ctx: RouteContext<()>) -> Result<Response> {
    let url = match req.url() {
        Ok(u) => u,
        Err(_) => return json_error(400, "Invalid request URL", true),
    };

    let mut date_param: Option<String> = None;
    let mut lesson_raw: Option<String> = None;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "date" => date_param = Some(v.into_owned()),
            "lesson" => lesson_raw = Some(v.into_owned()),
            _ => {}
        }
    }

    let today_msk = moscow_today(Date::now().as_millis() as i64);
    let target_date = match validate_date(date_param.as_deref(), today_msk) {
        Ok(d) => d,
        Err(msg) => return json_error(400, &msg, true),
    };

    let lesson_param = match validate_lesson_param(lesson_raw.as_deref()) {
        Ok(n) => n,
        Err(msg) => return json_error(400, &msg, true),
    };

    let date_str = target_date.to_string();
    let day_name = russian_day_name(target_date);
    let cache = Cache::default();
    let cache_key = free_rooms_cache_key(target_date, lesson_param);

    if let Ok(Some(mut cached)) = cache.get(&cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        let _ = cached
            .headers_mut()
            .set("X-Content-Type-Options", "nosniff");
        return Ok(cached);
    }

    let rooms_map = match load_rooms_dataset(&cache).await {
        Ok(m) => m,
        Err(err) => {
            console_error!("handle_free_rooms rooms dataset error: {}", err);
            return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
        }
    };

    let (substitutions, releases, bells, reservations) = match fetch_live_data(&cache).await {
        Ok(res) => res,
        Err(err) => {
            console_error!("handle_free_rooms live data error: {}", err);
            return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
        }
    };

    let response = compute_free_rooms(
        &date_str,
        day_name,
        &rooms_map,
        LiveScheduleData {
            substitutions: &substitutions,
            releases: &releases,
            bells: &bells,
            reservations: &reservations,
        },
        lesson_param,
    );

    let body = match serde_json::to_string(&response) {
        Ok(json) => json,
        Err(e) => {
            console_error!("handle_free_rooms serialization error: {}", e);
            return json_error(500, INTERNAL_SERVER_ERROR_MSG, true);
        }
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(API_CACHE_TTL_SECS), true) {
        let _ = cache.put(&cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(API_CACHE_TTL_SECS), true)
}

async fn handle_schedule(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let url = match req.url() {
        Ok(u) => u,
        Err(_) => return json_error(400, "Invalid request URL", true),
    };

    let mut class_param: Option<String> = None;
    let mut date_param: Option<String> = None;
    let mut rev_param: Option<String> = None;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "class" => class_param = Some(v.into_owned()),
            "date" => date_param = Some(v.into_owned()),
            "rev" => rev_param = Some(v.into_owned()),
            _ => {}
        }
    }

    let raw_class = match validate_class_param(class_param.as_deref()) {
        Ok(c) => c,
        Err(msg) => return json_error(400, &msg, true),
    };

    let today_msk = moscow_today(Date::now().as_millis() as i64);
    let target_date = match validate_date(date_param.as_deref(), today_msk) {
        Ok(d) => d,
        Err(msg) => return json_error(400, &msg, true),
    };

    let date_str = target_date.to_string();
    let day_name = russian_day_name(target_date);

    let mut verified_rev: Option<String> = None;
    let mut d1_live_payload: Option<LiveSnapshotPayload> = None;
    if let Ok(Some(candidate_rev)) = validate_rev_param(rev_param.as_deref())
        && let Ok(db) = ctx.env.d1("DB")
        && let Ok(Some(row)) = read_live_state(&db).await
        && row.rev == candidate_rev
        && let Ok(parsed) = serde_json::from_str::<LiveSnapshotPayload>(&row.payload_json)
    {
        verified_rev = Some(candidate_rev);
        d1_live_payload = Some(parsed);
    }

    let cache = Cache::default();
    let response_cache_key =
        schedule_cache_key_with_rev(&raw_class, target_date, verified_rev.as_deref());

    if let Ok(Some(mut cached)) = cache.get(&response_cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        let _ = cached
            .headers_mut()
            .set("X-Content-Type-Options", "nosniff");
        return Ok(cached);
    }

    let index_url = format!("{}/data/classes/index.html", UPSTREAM_BASE);
    let index_html = match fetch_cp1251_cached(&index_url, &cache).await {
        Ok(html) => html,
        Err(err) => {
            console_error!("handle_schedule classes index error: {}", err);
            return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
        }
    };

    let entries = parse_classes_index(&index_html);
    let Some(class_file) = find_class_file(&entries, &raw_class) else {
        return json_error(404, &format!("Class '{}' not found", raw_class), true);
    };

    let page_url = format!("{}/data/classes/{}", UPSTREAM_BASE, class_file);
    let page_html = match fetch_cp1251_cached(&page_url, &cache).await {
        Ok(html) => html,
        Err(err) => {
            console_error!("handle_schedule class page error: {}", err);
            return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
        }
    };

    let (canonical_name, base_lessons) = if day_name == "Воскресенье" {
        (raw_class.clone(), Vec::new())
    } else {
        parse_class_schedule_page(&page_html, &raw_class, day_name)
            .unwrap_or_else(|| (raw_class.clone(), Vec::new()))
    };

    let (substitutions, releases, bells, reservations) = if let Some(live) = d1_live_payload {
        (
            live.substitutions,
            live.releases,
            live.bells,
            live.reservations,
        )
    } else {
        match fetch_live_data(&cache).await {
            Ok(res) => res,
            Err(err) => {
                console_error!("handle_schedule live data error: {}", err);
                return json_error(502, UPSTREAM_UNAVAILABLE_MSG, true);
            }
        }
    };

    let teachers_opt = if day_name != "Воскресенье" {
        load_teachers_dataset(&cache).await.ok()
    } else {
        None
    };

    let expanded_subs = if !substitutions.absences.is_empty() {
        if let Some(ref teachers_map) = teachers_opt {
            expand_substitutions_with_absences(&date_str, day_name, &substitutions, teachers_map)
        } else {
            substitutions
        }
    } else {
        substitutions
    };

    let schedule = merge_schedule_with_teachers(
        &canonical_name,
        &date_str,
        day_name,
        base_lessons,
        LiveScheduleData {
            substitutions: &expanded_subs,
            releases: &releases,
            bells: &bells,
            reservations: &reservations,
        },
        teachers_opt.as_ref(),
    );

    let body = match serde_json::to_string(&schedule) {
        Ok(json) => json,
        Err(e) => {
            console_error!("handle_schedule serialization error: {}", e);
            return json_error(500, INTERNAL_SERVER_ERROR_MSG, true);
        }
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(API_CACHE_TTL_SECS), true) {
        let _ = cache.put(&response_cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(API_CACHE_TTL_SECS), true)
}

async fn load_teachers_dataset(
    cache: &Cache,
) -> std::result::Result<BTreeMap<String, HashMap<String, Vec<TeacherBaseLesson>>>, String> {
    let parsed_cache_key = "https://gymn19-cache.internal/parsed/teachers";
    if let Ok(Some(mut cached)) = cache.get(parsed_cache_key, true).await
        && let Ok(bytes) = cached.bytes().await
        && let Ok(parsed) = serde_json::from_slice(&bytes)
    {
        return Ok(parsed);
    }

    let index_url = format!("{}/data/teachers/index.html", UPSTREAM_BASE);
    let index_html = fetch_cp1251_cached(&index_url, cache).await?;
    let pages: Vec<String> = extract_index_pages(&index_html)
        .into_iter()
        .take(MAX_INDEX_PAGES)
        .collect();
    let parsed = if pages.is_empty() {
        parse_teachers_pages(&[index_html])
    } else {
        let urls: Vec<String> = pages
            .into_iter()
            .map(|name| format!("{}/data/teachers/{}", UPSTREAM_BASE, name))
            .collect();
        let html_pages = try_join_all(urls.iter().map(|u| fetch_cp1251_cached(u, cache))).await?;
        parse_teachers_pages(&html_pages)
    };

    if !parsed.is_empty()
        && let Ok(json_bytes) = serde_json::to_vec(&parsed)
        && let Ok(mut cache_resp) = Response::from_bytes(json_bytes)
    {
        let _ = cache_resp
            .headers_mut()
            .set("Content-Type", "application/json; charset=utf-8");
        let _ = cache_resp.headers_mut().set(
            "Cache-Control",
            &format!("public, max-age={}", HTML_CACHE_TTL_SECS),
        );
        let _ = cache.put(parsed_cache_key, cache_resp).await;
    }

    Ok(parsed)
}

async fn load_rooms_dataset(
    cache: &Cache,
) -> std::result::Result<BTreeMap<String, HashMap<String, Vec<RoomSlot>>>, String> {
    let parsed_cache_key = "https://gymn19-cache.internal/parsed/rooms";
    if let Ok(Some(mut cached)) = cache.get(parsed_cache_key, true).await
        && let Ok(bytes) = cached.bytes().await
        && let Ok(parsed) = serde_json::from_slice(&bytes)
    {
        return Ok(parsed);
    }

    let index_url = format!("{}/data/rooms/index.html", UPSTREAM_BASE);
    let index_html = fetch_cp1251_cached(&index_url, cache).await?;
    let pages: Vec<String> = extract_index_pages(&index_html)
        .into_iter()
        .take(MAX_INDEX_PAGES)
        .collect();
    let parsed = if pages.is_empty() {
        parse_rooms_pages(&[index_html])
    } else {
        let urls: Vec<String> = pages
            .into_iter()
            .map(|name| format!("{}/data/rooms/{}", UPSTREAM_BASE, name))
            .collect();
        let html_pages = try_join_all(urls.iter().map(|u| fetch_cp1251_cached(u, cache))).await?;
        parse_rooms_pages(&html_pages)
    };

    if !parsed.is_empty()
        && let Ok(json_bytes) = serde_json::to_vec(&parsed)
        && let Ok(mut cache_resp) = Response::from_bytes(json_bytes)
    {
        let _ = cache_resp
            .headers_mut()
            .set("Content-Type", "application/json; charset=utf-8");
        let _ = cache_resp.headers_mut().set(
            "Cache-Control",
            &format!("public, max-age={}", HTML_CACHE_TTL_SECS),
        );
        let _ = cache.put(parsed_cache_key, cache_resp).await;
    }

    Ok(parsed)
}

async fn fetch_live_data_direct() -> std::result::Result<
    (
        SubstitutionsResponse,
        ClassReleasesResponse,
        BellScheduleResponse,
        RoomReservationsResponse,
    ),
    String,
> {
    try_join4(
        fetch_json_direct::<SubstitutionsResponse>(&format!(
            "{}/api/schedule-upload/substitutions",
            UPSTREAM_BASE
        )),
        fetch_json_direct::<ClassReleasesResponse>(&format!(
            "{}/api/schedule-upload/class-releases",
            UPSTREAM_BASE
        )),
        fetch_json_direct::<BellScheduleResponse>(&format!(
            "{}/api/schedule-upload/bell-schedule",
            UPSTREAM_BASE
        )),
        fetch_json_direct::<RoomReservationsResponse>(&format!(
            "{}/api/schedule-upload/room-reservations",
            UPSTREAM_BASE
        )),
    )
    .await
}

async fn fetch_json_direct<T: DeserializeOwned>(url: &str) -> std::result::Result<T, String> {
    let parsed_url = Url::parse(url).map_err(|e| format!("Invalid upstream URL {}: {}", url, e))?;
    let bytes = with_timeout(
        async {
            let mut resp = Fetch::Url(parsed_url)
                .send()
                .await
                .map_err(|e| format!("Upstream fetch failed for {}: {}", url, e))?;

            let status = resp.status_code();
            if status != 200 {
                return Err(format!("Upstream {} returned HTTP {}", url, status));
            }

            read_bounded_response_body(&mut resp, MAX_UPSTREAM_BODY_BYTES).await
        },
        UPSTREAM_TIMEOUT_MS,
    )
    .await?;

    serde_json::from_slice(&bytes).map_err(|e| format!("Failed parsing JSON from {}: {}", url, e))
}

async fn fetch_live_data(
    cache: &Cache,
) -> std::result::Result<
    (
        SubstitutionsResponse,
        ClassReleasesResponse,
        BellScheduleResponse,
        RoomReservationsResponse,
    ),
    String,
> {
    try_join4(
        fetch_json_cached::<SubstitutionsResponse>(
            &format!("{}/api/schedule-upload/substitutions", UPSTREAM_BASE),
            "https://gymn19-cache.internal/live/substitutions",
            cache,
        ),
        fetch_json_cached::<ClassReleasesResponse>(
            &format!("{}/api/schedule-upload/class-releases", UPSTREAM_BASE),
            "https://gymn19-cache.internal/live/class-releases",
            cache,
        ),
        fetch_json_cached::<BellScheduleResponse>(
            &format!("{}/api/schedule-upload/bell-schedule", UPSTREAM_BASE),
            "https://gymn19-cache.internal/live/bell-schedule",
            cache,
        ),
        fetch_json_cached::<RoomReservationsResponse>(
            &format!("{}/api/schedule-upload/room-reservations", UPSTREAM_BASE),
            "https://gymn19-cache.internal/live/room-reservations",
            cache,
        ),
    )
    .await
}

fn natural_class_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    fn split_num_prefix(s: &str) -> (Option<u32>, String) {
        let trimmed = s.trim();
        let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
        let rest: String = trimmed
            .chars()
            .skip(digits.len())
            .flat_map(|c| c.to_lowercase())
            .collect();
        (digits.parse::<u32>().ok(), rest)
    }

    let (na, ra) = split_num_prefix(a);
    let (nb, rb) = split_num_prefix(b);
    match (na, nb) {
        (Some(x), Some(y)) => x.cmp(&y).then_with(|| ra.cmp(&rb)).then_with(|| a.cmp(b)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => ra.cmp(&rb).then_with(|| a.cmp(b)),
    }
}

async fn with_timeout<F, T>(fut: F, timeout_ms: u64) -> std::result::Result<T, String>
where
    F: std::future::Future<Output = std::result::Result<T, String>>,
{
    let delay = Delay::from(std::time::Duration::from_millis(timeout_ms));
    let fut = pin!(fut);
    let delay = pin!(delay);
    match select(fut, delay).await {
        Either::Left((res, _)) => res,
        Either::Right((_, _)) => Err(format!("Upstream timeout after {} ms", timeout_ms)),
    }
}

async fn read_bounded_response_body(
    resp: &mut Response,
    max_bytes: usize,
) -> std::result::Result<Vec<u8>, String> {
    if let Ok(Some(cl)) = resp.headers().get("content-length")
        && let Ok(parsed) = cl.trim().parse::<usize>()
        && parsed > max_bytes
    {
        return Err(format!("Upstream Content-Length {} exceeds limit", parsed));
    }

    let mut stream = resp
        .stream()
        .map_err(|e| format!("Failed opening upstream stream: {}", e))?;
    let mut buf = Vec::new();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Failed reading upstream chunk: {}", e))?;
        if buf.len().saturating_add(bytes.len()) > max_bytes {
            return Err("Upstream response exceeded max size".to_string());
        }
        buf.extend_from_slice(&bytes);
    }
    Ok(buf)
}

async fn fetch_cp1251_cached(url: &str, cache: &Cache) -> std::result::Result<String, String> {
    if let Ok(Some(mut cached)) = cache.get(url, true).await
        && let Ok(bytes) = cached.bytes().await
    {
        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(&bytes);
        return Ok(decoded.into_owned());
    }

    let parsed_url = Url::parse(url).map_err(|e| format!("Invalid upstream URL {}: {}", url, e))?;
    let bytes = with_timeout(
        async {
            let mut resp = Fetch::Url(parsed_url)
                .send()
                .await
                .map_err(|e| format!("Upstream fetch failed for {}: {}", url, e))?;

            let status = resp.status_code();
            if !(200..300).contains(&status) {
                return Err(format!("Upstream {} returned HTTP {}", url, status));
            }

            read_bounded_response_body(&mut resp, MAX_UPSTREAM_BODY_BYTES).await
        },
        UPSTREAM_TIMEOUT_MS,
    )
    .await?;

    let decoded = {
        let (cow, _, _) = encoding_rs::WINDOWS_1251.decode(&bytes);
        cow.into_owned()
    };

    let lower = decoded.to_ascii_lowercase();
    let has_valid_markup = !bytes.is_empty() && (lower.contains("<table") || lower.contains("<a"));
    if has_valid_markup && let Ok(mut to_cache) = Response::from_bytes(bytes) {
        let _ = to_cache.headers_mut().set(
            "Cache-Control",
            &format!("public, max-age={}", HTML_CACHE_TTL_SECS),
        );
        let _ = to_cache
            .headers_mut()
            .set("Content-Type", "text/html; charset=windows-1251");
        let _ = cache.put(url, to_cache).await;
    }

    Ok(decoded)
}

async fn fetch_json_cached<T: DeserializeOwned>(
    url: &str,
    cache_key: &str,
    cache: &Cache,
) -> std::result::Result<T, String> {
    if let Ok(Some(mut cached)) = cache.get(cache_key, true).await
        && let Ok(bytes) = cached.bytes().await
        && let Ok(parsed) = serde_json::from_slice::<T>(&bytes)
    {
        return Ok(parsed);
    }

    let parsed_url = Url::parse(url).map_err(|e| format!("Invalid upstream URL {}: {}", url, e))?;
    let bytes = with_timeout(
        async {
            let mut resp = Fetch::Url(parsed_url)
                .send()
                .await
                .map_err(|e| format!("Upstream fetch failed for {}: {}", url, e))?;

            let status = resp.status_code();
            if status != 200 {
                return Err(format!("Upstream {} returned HTTP {}", url, status));
            }

            read_bounded_response_body(&mut resp, MAX_UPSTREAM_BODY_BYTES).await
        },
        UPSTREAM_TIMEOUT_MS,
    )
    .await?;

    let parsed: T = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Failed parsing JSON from {}: {}", url, e))?;

    if let Ok(mut to_cache) = Response::from_bytes(bytes) {
        let _ = to_cache.headers_mut().set(
            "Cache-Control",
            &format!("public, max-age={}", LIVE_CACHE_TTL_SECS),
        );
        let _ = to_cache
            .headers_mut()
            .set("Content-Type", "application/json; charset=utf-8");
        let _ = cache.put(cache_key, to_cache).await;
    }

    Ok(parsed)
}

async fn read_bounded_request_body(
    req: &mut Request,
    max_bytes: usize,
) -> std::result::Result<Vec<u8>, (u16, &'static str)> {
    if let Ok(Some(cl)) = req.headers().get("content-length")
        && let Ok(parsed) = cl.trim().parse::<usize>()
        && parsed > max_bytes
    {
        return Err((413, "Request payload too large"));
    }

    let mut stream = req
        .stream()
        .map_err(|_| (400, "Failed to read request body"))?;
    let mut buf = Vec::with_capacity(max_bytes + 1);
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|_| (400, "Failed to read request body"))?;
        if buf.len().saturating_add(bytes.len()) > max_bytes {
            return Err((413, "Request payload too large"));
        }
        buf.extend_from_slice(&bytes);
    }
    Ok(buf)
}

fn ping_no_content_response() -> Result<Response> {
    let mut resp = Response::empty()?.with_status(204);
    let headers = resp.headers_mut();
    headers.set("Cache-Control", "no-store")?;
    headers.set("X-Content-Type-Options", "nosniff")?;
    Ok(resp)
}

async fn handle_ping(mut req: Request, env: Env) -> Result<Response> {
    let bytes = match read_bounded_request_body(&mut req, MAX_PING_BODY_BYTES).await {
        Ok(b) => b,
        Err((status, msg)) => return json_error(status, msg, false),
    };

    let payload: PingRequest = match serde_json::from_slice(&bytes) {
        Ok(p) => p,
        Err(_) => return json_error(400, "Invalid JSON payload", false),
    };

    let id = match validate_uuid_v4(&payload.id) {
        Ok(v) => v,
        Err(msg) => return json_error(400, &msg, false),
    };
    let platform = match validate_platform(&payload.platform) {
        Ok(v) => v,
        Err(msg) => return json_error(400, &msg, false),
    };

    let today = moscow_today(Date::now().as_millis() as i64).to_string();
    let cache = Cache::default();
    let seen_key = format!("https://gymn19-cache.internal/ping-seen/{}/{}", today, id);

    if let Ok(Some(_)) = cache.get(&seen_key, true).await {
        return ping_no_content_response();
    }

    let db = match env.d1("DB") {
        Ok(db) => db,
        Err(e) => {
            console_error!("handle_ping D1 binding error: {}", e);
            return json_error(500, INTERNAL_DB_ERROR_MSG, false);
        }
    };

    if let Err(e) = upsert_client_ping(&db, &id, platform, &today).await {
        console_error!("handle_ping D1 upsert error: {}", e);
        return json_error(500, INTERNAL_DB_ERROR_MSG, false);
    }

    if let Ok(mut marker) = Response::ok("1") {
        let _ = marker.headers_mut().set(
            "Cache-Control",
            &format!("public, max-age={}", PING_SEEN_TTL_SECS),
        );
        let _ = cache.put(&seen_key, marker).await;
    }

    ping_no_content_response()
}

async fn fetch_stats_for_today(
    env: &Env,
    cache: &Cache,
) -> std::result::Result<(StatsResponse, String), &'static str> {
    let today = moscow_today(Date::now().as_millis() as i64);
    let today_str = today.to_string();
    let data_cache_key = format!("https://gymn19-cache.internal/stats-data/{}", today_str);

    if let Ok(Some(mut cached)) = cache.get(&data_cache_key, true).await
        && let Ok(bytes) = cached.bytes().await
        && let Ok(stats) = serde_json::from_slice::<StatsResponse>(&bytes)
    {
        return Ok((stats, today_str));
    }

    let db = env.d1("DB").map_err(|e| {
        console_error!("fetch_stats D1 binding error: {}", e);
        INTERNAL_DB_ERROR_MSG
    })?;
    let week_start = (today - Duration::days(6)).to_string();
    let stats = query_stats(&db, &today_str, &week_start)
        .await
        .map_err(|e| {
            console_error!("fetch_stats D1 query error: {}", e);
            INTERNAL_DB_ERROR_MSG
        })?;

    if let Ok(json_bytes) = serde_json::to_vec(&stats)
        && let Ok(mut cache_resp) = Response::from_bytes(json_bytes)
    {
        let _ = cache_resp
            .headers_mut()
            .set("Content-Type", "application/json; charset=utf-8");
        let _ = cache_resp.headers_mut().set(
            "Cache-Control",
            &format!("public, max-age={}", STATS_CACHE_TTL_SECS),
        );
        let _ = cache.put(&data_cache_key, cache_resp).await;
    }

    Ok((stats, today_str))
}

async fn handle_stats(_req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let cache = Cache::default();
    let cache_key = "https://gymn19-cache.internal/api/stats";

    if let Ok(Some(mut cached)) = cache.get(cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        let _ = cached
            .headers_mut()
            .set("X-Content-Type-Options", "nosniff");
        return Ok(cached);
    }

    let (stats, _) = match fetch_stats_for_today(&ctx.env, &cache).await {
        Ok(res) => res,
        Err(msg) => return json_error(500, msg, true),
    };

    let body = match serde_json::to_string(&stats) {
        Ok(json) => json,
        Err(e) => {
            console_error!("handle_stats serialization error: {}", e);
            return json_error(500, INTERNAL_SERVER_ERROR_MSG, true);
        }
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(STATS_CACHE_TTL_SECS), true) {
        let _ = cache.put(cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(STATS_CACHE_TTL_SECS), true)
}

async fn handle_stats_badge(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let url = match req.url() {
        Ok(u) => u,
        Err(_) => return json_error(400, "Invalid request URL", true),
    };

    let mut metric_param: Option<String> = None;
    for (k, v) in url.query_pairs() {
        if k.as_ref() == "metric" {
            metric_param = Some(v.into_owned());
        }
    }

    let metric = match validate_stats_metric(metric_param.as_deref()) {
        Ok(m) => m,
        Err(msg) => return json_error(400, &msg, true),
    };

    let cache = Cache::default();
    let cache_key = stats_badge_cache_key(metric);
    if let Ok(Some(mut cached)) = cache.get(&cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        let _ = cached
            .headers_mut()
            .set("X-Content-Type-Options", "nosniff");
        return Ok(cached);
    }

    let (stats, _) = match fetch_stats_for_today(&ctx.env, &cache).await {
        Ok(res) => res,
        Err(msg) => return json_error(500, msg, true),
    };

    let count = match metric {
        StatsMetric::Wau => stats.wau,
        StatsMetric::Dau => stats.dau,
        StatsMetric::Total => stats.total,
    };

    let badge = BadgeResponse {
        schema_version: 1,
        label: metric.badge_label().to_string(),
        message: count.to_string(),
        color: "8C3B3E".to_string(),
        cache_seconds: STATS_CACHE_TTL_SECS,
    };

    let body = match serde_json::to_string(&badge) {
        Ok(json) => json,
        Err(e) => {
            console_error!("handle_stats_badge serialization error: {}", e);
            return json_error(500, INTERNAL_SERVER_ERROR_MSG, true);
        }
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(STATS_CACHE_TTL_SECS), true) {
        let _ = cache.put(&cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(STATS_CACHE_TTL_SECS), true)
}

async fn handle_stats_html(_req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let cache = Cache::default();
    let cache_key = "https://gymn19-cache.internal/stats.html";

    if let Ok(Some(cached)) = cache.get(cache_key, true).await {
        return Ok(cached);
    }

    let (stats, today_str) = match fetch_stats_for_today(&ctx.env, &cache).await {
        Ok(res) => res,
        Err(_) => {
            return build_html_response(
                500,
                "<!doctype html><html lang=\"ru\"><head><meta charset=\"utf-8\"><title>Расписание 19</title></head><body><p>Сервис статистики временно недоступен.</p></body></html>",
                None,
            );
        }
    };

    let html = render_stats_html(&stats, &today_str);
    if let Ok(cache_resp) = build_html_response(200, &html, Some(STATS_CACHE_TTL_SECS)) {
        let _ = cache.put(cache_key, cache_resp).await;
    }

    build_html_response(200, &html, Some(STATS_CACHE_TTL_SECS))
}

fn cors_preflight_response() -> Result<Response> {
    let mut resp = Response::empty()?.with_status(204);
    let headers = resp.headers_mut();
    headers.set("Access-Control-Allow-Origin", "*")?;
    headers.set("Access-Control-Allow-Methods", "GET, HEAD, OPTIONS")?;
    headers.set("Access-Control-Allow-Headers", "Content-Type")?;
    headers.set("Access-Control-Max-Age", "86400")?;
    Ok(resp)
}

fn build_html_response(status: u16, body: &str, max_age_secs: Option<u32>) -> Result<Response> {
    let mut resp = Response::ok(body)?.with_status(status);
    let headers = resp.headers_mut();
    headers.set("Content-Type", "text/html; charset=utf-8")?;
    headers.set(
        "Content-Security-Policy",
        "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    )?;
    headers.set("X-Content-Type-Options", "nosniff")?;
    headers.set("X-Frame-Options", "DENY")?;
    headers.set("Referrer-Policy", "no-referrer")?;
    if let Some(secs) = max_age_secs {
        headers.set("Cache-Control", &format!("public, max-age={}", secs))?;
    } else {
        headers.set("Cache-Control", "no-store")?;
    }
    Ok(resp)
}

fn method_not_allowed_response(allow: &str, cors: bool) -> Result<Response> {
    let mut resp = json_error(405, "Method not allowed", cors)?;
    resp.headers_mut().set("Allow", allow)?;
    Ok(resp)
}

fn json_error(status: u16, message: &str, cors: bool) -> Result<Response> {
    let payload = ErrorResponse {
        error: message.to_string(),
    };
    let body = serde_json::to_string(&payload)
        .unwrap_or_else(|_| r#"{"error":"Internal serialization error"}"#.to_string());
    build_json_response(status, &body, None, cors)
}

fn build_json_response(
    status: u16,
    body: &str,
    max_age_secs: Option<u32>,
    cors: bool,
) -> Result<Response> {
    let mut resp = Response::ok(body)?.with_status(status);
    let headers = resp.headers_mut();
    headers.set("Content-Type", "application/json; charset=utf-8")?;
    headers.set("X-Content-Type-Options", "nosniff")?;
    if cors {
        headers.set("Access-Control-Allow-Origin", "*")?;
    }
    if let Some(secs) = max_age_secs {
        headers.set("Cache-Control", &format!("public, max-age={}", secs))?;
    }
    Ok(resp)
}
