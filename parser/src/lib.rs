pub mod merge;
pub mod models;
pub mod parser;
pub mod stats;
pub mod validation;

use std::collections::{BTreeMap, HashMap};

use chrono::Duration;
use futures_util::future::{try_join_all, try_join4};
use serde::de::DeserializeOwned;
use worker::*;

use crate::merge::{
    LiveScheduleData, compute_free_rooms, merge_schedule, merge_teacher_schedule, moscow_today,
    russian_day_name,
};
use crate::models::{
    BadgeResponse, BellScheduleResponse, ClassReleasesResponse, ErrorResponse, PingRequest,
    RoomReservationsResponse, RoomSlot, StatsResponse, SubstitutionsResponse, TeacherBaseLesson,
};
use crate::parser::{
    extract_index_pages, find_class_file, normalize_text_key, parse_class_schedule_page,
    parse_classes_index, parse_rooms_pages, parse_teachers_pages,
};
use crate::stats::{query_stats, render_stats_html, upsert_client_ping};
use crate::validation::{
    StatsMetric, free_rooms_cache_key, schedule_cache_key, stats_badge_cache_key,
    teacher_cache_key, validate_class_param, validate_date, validate_lesson_param,
    validate_platform, validate_stats_metric, validate_teacher_param, validate_uuid_v4,
};

const UPSTREAM_BASE: &str = "https://rasp.gymn19.ru";
const HTML_CACHE_TTL_SECS: u32 = 21_600; // 6 hours
const API_CACHE_TTL_SECS: u32 = 600; // 10 minutes
const STATS_CACHE_TTL_SECS: u32 = 300; // 5 minutes
const MAX_PING_BODY_BYTES: usize = 256;

#[event(fetch)]
async fn main(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    match req.method() {
        Method::Get => {}
        Method::Post if req.path() == "/api/ping" => {}
        Method::Options => return cors_preflight_response(),
        _ => return method_not_allowed_response(),
    }

    Router::new()
        .get_async("/", handle_stats_html)
        .get_async("/stats", handle_stats_html)
        .get_async("/api/schedule", handle_schedule)
        .get_async("/api/classes", handle_classes)
        .get_async("/api/teachers", handle_teachers)
        .get_async("/api/teacher", handle_teacher)
        .get_async("/api/free-rooms", handle_free_rooms)
        .get_async("/api/stats", handle_stats)
        .get_async("/api/stats/badge", handle_stats_badge)
        .post_async("/api/ping", handle_ping)
        .run(req, env)
        .await
}

async fn handle_classes(_req: Request, _ctx: RouteContext<()>) -> Result<Response> {
    let cache = Cache::default();
    let cache_key = "https://gymn19-cache.internal/api/classes";

    if let Ok(Some(mut cached)) = cache.get(cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        return Ok(cached);
    }

    let index_url = format!("{}/data/classes/index.html", UPSTREAM_BASE);
    let index_html = match fetch_cp1251_cached(&index_url, &cache).await {
        Ok(html) => html,
        Err(err) => return json_error(502, &err),
    };

    let entries = parse_classes_index(&index_html);
    let mut classes: Vec<String> = entries.into_iter().flat_map(|e| e.class_names).collect();
    classes.sort_by(|a, b| natural_class_cmp(a, b));
    classes.dedup();

    let body = match serde_json::to_string(&classes) {
        Ok(json) => json,
        Err(e) => return json_error(500, &format!("Serialization error: {}", e)),
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(HTML_CACHE_TTL_SECS)) {
        let _ = cache.put(cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(HTML_CACHE_TTL_SECS))
}

async fn handle_teachers(_req: Request, _ctx: RouteContext<()>) -> Result<Response> {
    let cache = Cache::default();
    let cache_key = "https://gymn19-cache.internal/api/teachers";

    if let Ok(Some(mut cached)) = cache.get(cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        return Ok(cached);
    }

    let teachers_map = match load_teachers_dataset(&cache).await {
        Ok(m) => m,
        Err(err) => return json_error(502, &err),
    };

    let names: Vec<String> = teachers_map.into_keys().collect();
    let body = match serde_json::to_string(&names) {
        Ok(json) => json,
        Err(e) => return json_error(500, &format!("Serialization error: {}", e)),
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(HTML_CACHE_TTL_SECS)) {
        let _ = cache.put(cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(HTML_CACHE_TTL_SECS))
}

async fn handle_teacher(req: Request, _ctx: RouteContext<()>) -> Result<Response> {
    let url = match req.url() {
        Ok(u) => u,
        Err(e) => return json_error(400, &format!("Invalid request URL: {}", e)),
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
        Err(msg) => return json_error(400, &msg),
    };

    let today_msk = moscow_today(Date::now().as_millis() as i64);
    let target_date = match validate_date(date_param.as_deref(), today_msk) {
        Ok(d) => d,
        Err(msg) => return json_error(400, &msg),
    };

    let date_str = target_date.to_string();
    let day_name = russian_day_name(target_date);
    let name_key = normalize_text_key(&raw_name);

    let cache = Cache::default();
    let cache_key = teacher_cache_key(&raw_name, target_date);

    if let Ok(Some(mut cached)) = cache.get(&cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        return Ok(cached);
    }

    let teachers_map = match load_teachers_dataset(&cache).await {
        Ok(m) => m,
        Err(err) => return json_error(502, &err),
    };

    let Some((canonical_name, day_map)) = teachers_map
        .into_iter()
        .find(|(k, _)| normalize_text_key(k) == name_key)
    else {
        return json_error(404, &format!("Teacher '{}' not found", raw_name));
    };

    let rooms_map = match load_rooms_dataset(&cache).await {
        Ok(m) => m,
        Err(err) => return json_error(502, &err),
    };

    let (substitutions, releases, bells, reservations) = match fetch_live_data().await {
        Ok(res) => res,
        Err(err) => return json_error(502, &err),
    };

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
            substitutions: &substitutions,
            releases: &releases,
            bells: &bells,
            reservations: &reservations,
        },
    );

    let body = match serde_json::to_string(&response) {
        Ok(json) => json,
        Err(e) => return json_error(500, &format!("Serialization error: {}", e)),
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(API_CACHE_TTL_SECS)) {
        let _ = cache.put(&cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(API_CACHE_TTL_SECS))
}

async fn handle_free_rooms(req: Request, _ctx: RouteContext<()>) -> Result<Response> {
    let url = match req.url() {
        Ok(u) => u,
        Err(e) => return json_error(400, &format!("Invalid request URL: {}", e)),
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
        Err(msg) => return json_error(400, &msg),
    };

    let lesson_param = match validate_lesson_param(lesson_raw.as_deref()) {
        Ok(n) => n,
        Err(msg) => return json_error(400, &msg),
    };

    let date_str = target_date.to_string();
    let day_name = russian_day_name(target_date);
    let cache = Cache::default();
    let cache_key = free_rooms_cache_key(target_date, lesson_param);

    if let Ok(Some(mut cached)) = cache.get(&cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        return Ok(cached);
    }

    let rooms_map = match load_rooms_dataset(&cache).await {
        Ok(m) => m,
        Err(err) => return json_error(502, &err),
    };

    let (substitutions, releases, bells, reservations) = match fetch_live_data().await {
        Ok(res) => res,
        Err(err) => return json_error(502, &err),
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
        Err(e) => return json_error(500, &format!("Serialization error: {}", e)),
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(API_CACHE_TTL_SECS)) {
        let _ = cache.put(&cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(API_CACHE_TTL_SECS))
}

async fn handle_schedule(req: Request, _ctx: RouteContext<()>) -> Result<Response> {
    let url = match req.url() {
        Ok(u) => u,
        Err(e) => return json_error(400, &format!("Invalid request URL: {}", e)),
    };

    let mut class_param: Option<String> = None;
    let mut date_param: Option<String> = None;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "class" => class_param = Some(v.into_owned()),
            "date" => date_param = Some(v.into_owned()),
            _ => {}
        }
    }

    let raw_class = match validate_class_param(class_param.as_deref()) {
        Ok(c) => c,
        Err(msg) => return json_error(400, &msg),
    };

    let today_msk = moscow_today(Date::now().as_millis() as i64);
    let target_date = match validate_date(date_param.as_deref(), today_msk) {
        Ok(d) => d,
        Err(msg) => return json_error(400, &msg),
    };

    let date_str = target_date.to_string();
    let day_name = russian_day_name(target_date);

    let cache = Cache::default();
    let response_cache_key = schedule_cache_key(&raw_class, target_date);

    if let Ok(Some(mut cached)) = cache.get(&response_cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        return Ok(cached);
    }

    let index_url = format!("{}/data/classes/index.html", UPSTREAM_BASE);
    let index_html = match fetch_cp1251_cached(&index_url, &cache).await {
        Ok(html) => html,
        Err(err) => return json_error(502, &err),
    };

    let entries = parse_classes_index(&index_html);
    let Some(class_file) = find_class_file(&entries, &raw_class) else {
        return json_error(404, &format!("Class '{}' not found", raw_class));
    };

    let page_url = format!("{}/data/classes/{}", UPSTREAM_BASE, class_file);
    let page_html = match fetch_cp1251_cached(&page_url, &cache).await {
        Ok(html) => html,
        Err(err) => return json_error(502, &err),
    };

    let (canonical_name, base_lessons) = if day_name == "Воскресенье" {
        (raw_class.clone(), Vec::new())
    } else {
        parse_class_schedule_page(&page_html, &raw_class, day_name)
            .unwrap_or_else(|| (raw_class.clone(), Vec::new()))
    };

    let (substitutions, releases, bells, reservations) = match fetch_live_data().await {
        Ok(res) => res,
        Err(err) => return json_error(502, &err),
    };

    let schedule = merge_schedule(
        &canonical_name,
        &date_str,
        day_name,
        base_lessons,
        LiveScheduleData {
            substitutions: &substitutions,
            releases: &releases,
            bells: &bells,
            reservations: &reservations,
        },
    );

    let body = match serde_json::to_string(&schedule) {
        Ok(json) => json,
        Err(e) => return json_error(500, &format!("Serialization error: {}", e)),
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(API_CACHE_TTL_SECS)) {
        let _ = cache.put(&response_cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(API_CACHE_TTL_SECS))
}

async fn load_teachers_dataset(
    cache: &Cache,
) -> std::result::Result<BTreeMap<String, HashMap<String, Vec<TeacherBaseLesson>>>, String> {
    let index_url = format!("{}/data/teachers/index.html", UPSTREAM_BASE);
    let index_html = fetch_cp1251_cached(&index_url, cache).await?;
    let pages = extract_index_pages(&index_html);
    if pages.is_empty() {
        return Ok(parse_teachers_pages(&[index_html]));
    }
    let urls: Vec<String> = pages
        .into_iter()
        .map(|name| format!("{}/data/teachers/{}", UPSTREAM_BASE, name))
        .collect();
    let html_pages = try_join_all(urls.iter().map(|u| fetch_cp1251_cached(u, cache))).await?;
    Ok(parse_teachers_pages(&html_pages))
}

async fn load_rooms_dataset(
    cache: &Cache,
) -> std::result::Result<BTreeMap<String, HashMap<String, Vec<RoomSlot>>>, String> {
    let index_url = format!("{}/data/rooms/index.html", UPSTREAM_BASE);
    let index_html = fetch_cp1251_cached(&index_url, cache).await?;
    let pages = extract_index_pages(&index_html);
    if pages.is_empty() {
        return Ok(parse_rooms_pages(&[index_html]));
    }
    let urls: Vec<String> = pages
        .into_iter()
        .map(|name| format!("{}/data/rooms/{}", UPSTREAM_BASE, name))
        .collect();
    let html_pages = try_join_all(urls.iter().map(|u| fetch_cp1251_cached(u, cache))).await?;
    Ok(parse_rooms_pages(&html_pages))
}

async fn fetch_live_data() -> std::result::Result<
    (
        SubstitutionsResponse,
        ClassReleasesResponse,
        BellScheduleResponse,
        RoomReservationsResponse,
    ),
    String,
> {
    try_join4(
        fetch_json::<SubstitutionsResponse>(&format!(
            "{}/api/schedule-upload/substitutions",
            UPSTREAM_BASE
        )),
        fetch_json::<ClassReleasesResponse>(&format!(
            "{}/api/schedule-upload/class-releases",
            UPSTREAM_BASE
        )),
        fetch_json::<BellScheduleResponse>(&format!(
            "{}/api/schedule-upload/bell-schedule",
            UPSTREAM_BASE
        )),
        fetch_json::<RoomReservationsResponse>(&format!(
            "{}/api/schedule-upload/room-reservations",
            UPSTREAM_BASE
        )),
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

async fn fetch_cp1251_cached(url: &str, cache: &Cache) -> std::result::Result<String, String> {
    if let Ok(Some(mut cached)) = cache.get(url, true).await
        && let Ok(bytes) = cached.bytes().await
    {
        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(&bytes);
        return Ok(decoded.into_owned());
    }

    let parsed_url = Url::parse(url).map_err(|e| format!("Invalid upstream URL {}: {}", url, e))?;
    let mut resp = Fetch::Url(parsed_url)
        .send()
        .await
        .map_err(|e| format!("Upstream fetch failed for {}: {}", url, e))?;

    let status = resp.status_code();
    if !(200..300).contains(&status) {
        return Err(format!("Upstream {} returned HTTP {}", url, status));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading bytes from {}: {}", url, e))?;

    if let Ok(mut to_cache) = Response::from_bytes(bytes.clone()) {
        let _ = to_cache.headers_mut().set(
            "Cache-Control",
            &format!("public, max-age={}", HTML_CACHE_TTL_SECS),
        );
        let _ = to_cache
            .headers_mut()
            .set("Content-Type", "text/html; charset=windows-1251");
        let _ = cache.put(url, to_cache).await;
    }

    let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(&bytes);
    Ok(decoded.into_owned())
}

async fn fetch_json<T: DeserializeOwned>(url: &str) -> std::result::Result<T, String> {
    let parsed_url = Url::parse(url).map_err(|e| format!("Invalid upstream URL {}: {}", url, e))?;
    let mut resp = Fetch::Url(parsed_url)
        .send()
        .await
        .map_err(|e| format!("Upstream fetch failed for {}: {}", url, e))?;

    let status = resp.status_code();
    if !(200..300).contains(&status) {
        return Err(format!("Upstream {} returned HTTP {}", url, status));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed reading JSON from {}: {}", url, e))?;

    serde_json::from_slice(&bytes).map_err(|e| format!("Failed parsing JSON from {}: {}", url, e))
}

fn cors_preflight_response() -> Result<Response> {
    let mut resp = Response::empty()?.with_status(204);
    let headers = resp.headers_mut();
    headers.set("Access-Control-Allow-Origin", "*")?;
    headers.set("Access-Control-Allow-Methods", "GET, POST, OPTIONS")?;
    headers.set("Access-Control-Allow-Headers", "Content-Type")?;
    headers.set("Access-Control-Max-Age", "86400")?;
    Ok(resp)
}

async fn handle_ping(mut req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let bytes = match req.bytes().await {
        Ok(b) => b,
        Err(e) => return json_error(400, &format!("Failed to read request body: {}", e)),
    };

    if bytes.len() > MAX_PING_BODY_BYTES {
        return json_error(400, "Request payload too large");
    }

    let payload: PingRequest = match serde_json::from_slice(&bytes) {
        Ok(p) => p,
        Err(_) => return json_error(400, "Invalid JSON payload"),
    };

    let id = match validate_uuid_v4(&payload.id) {
        Ok(v) => v,
        Err(msg) => return json_error(400, &msg),
    };
    let platform = match validate_platform(&payload.platform) {
        Ok(v) => v,
        Err(msg) => return json_error(400, &msg),
    };

    let db = ctx.env.d1("DB")?;
    let today = moscow_today(Date::now().as_millis() as i64).to_string();
    if let Err(e) = upsert_client_ping(&db, &id, platform, &today).await {
        return json_error(500, &format!("Database error: {}", e));
    }

    let mut resp = Response::empty()?.with_status(204);
    let headers = resp.headers_mut();
    headers.set("Cache-Control", "no-store")?;
    headers.set("Access-Control-Allow-Origin", "*")?;
    Ok(resp)
}

async fn fetch_stats_for_today(env: &Env) -> std::result::Result<(StatsResponse, String), String> {
    let db = env
        .d1("DB")
        .map_err(|e| format!("D1 binding error: {}", e))?;
    let today = moscow_today(Date::now().as_millis() as i64);
    let today_str = today.to_string();
    let week_start = (today - Duration::days(6)).to_string();
    let stats = query_stats(&db, &today_str, &week_start)
        .await
        .map_err(|e| format!("Database query error: {}", e))?;
    Ok((stats, today_str))
}

async fn handle_stats(_req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let cache = Cache::default();
    let cache_key = "https://gymn19-cache.internal/api/stats";

    if let Ok(Some(mut cached)) = cache.get(cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        return Ok(cached);
    }

    let (stats, _) = match fetch_stats_for_today(&ctx.env).await {
        Ok(res) => res,
        Err(err) => return json_error(500, &err),
    };

    let body = match serde_json::to_string(&stats) {
        Ok(json) => json,
        Err(e) => return json_error(500, &format!("Serialization error: {}", e)),
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(STATS_CACHE_TTL_SECS)) {
        let _ = cache.put(cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(STATS_CACHE_TTL_SECS))
}

async fn handle_stats_badge(req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let url = match req.url() {
        Ok(u) => u,
        Err(e) => return json_error(400, &format!("Invalid request URL: {}", e)),
    };

    let mut metric_param: Option<String> = None;
    for (k, v) in url.query_pairs() {
        if k.as_ref() == "metric" {
            metric_param = Some(v.into_owned());
        }
    }

    let metric = match validate_stats_metric(metric_param.as_deref()) {
        Ok(m) => m,
        Err(msg) => return json_error(400, &msg),
    };

    let cache = Cache::default();
    let cache_key = stats_badge_cache_key(metric);
    if let Ok(Some(mut cached)) = cache.get(&cache_key, true).await {
        let _ = cached.headers_mut().set("Access-Control-Allow-Origin", "*");
        return Ok(cached);
    }

    let (stats, _) = match fetch_stats_for_today(&ctx.env).await {
        Ok(res) => res,
        Err(err) => return json_error(500, &err),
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
        Err(e) => return json_error(500, &format!("Serialization error: {}", e)),
    };

    if let Ok(cache_resp) = build_json_response(200, &body, Some(STATS_CACHE_TTL_SECS)) {
        let _ = cache.put(&cache_key, cache_resp).await;
    }

    build_json_response(200, &body, Some(STATS_CACHE_TTL_SECS))
}

async fn handle_stats_html(_req: Request, ctx: RouteContext<()>) -> Result<Response> {
    let cache = Cache::default();
    let cache_key = "https://gymn19-cache.internal/stats.html";

    if let Ok(Some(cached)) = cache.get(cache_key, true).await {
        return Ok(cached);
    }

    let (stats, today_str) = match fetch_stats_for_today(&ctx.env).await {
        Ok(res) => res,
        Err(err) => return json_error(500, &err),
    };

    let html = render_stats_html(&stats, &today_str);
    if let Ok(cache_resp) = build_html_response(200, &html, STATS_CACHE_TTL_SECS) {
        let _ = cache.put(cache_key, cache_resp).await;
    }

    build_html_response(200, &html, STATS_CACHE_TTL_SECS)
}

fn build_html_response(status: u16, body: &str, max_age_secs: u32) -> Result<Response> {
    let mut resp = Response::ok(body)?.with_status(status);
    let headers = resp.headers_mut();
    headers.set("Content-Type", "text/html; charset=utf-8")?;
    headers.set(
        "Cache-Control",
        &format!("public, max-age={}", max_age_secs),
    )?;
    Ok(resp)
}

fn method_not_allowed_response() -> Result<Response> {
    let mut resp = json_error(405, "Method not allowed")?;
    resp.headers_mut().set("Allow", "GET, OPTIONS")?;
    Ok(resp)
}

fn json_error(status: u16, message: &str) -> Result<Response> {
    let payload = ErrorResponse {
        error: message.to_string(),
    };
    let body = serde_json::to_string(&payload)
        .unwrap_or_else(|_| r#"{"error":"Internal serialization error"}"#.to_string());
    build_json_response(status, &body, None)
}

fn build_json_response(status: u16, body: &str, max_age_secs: Option<u32>) -> Result<Response> {
    let mut resp = Response::ok(body)?.with_status(status);
    let headers = resp.headers_mut();
    headers.set("Content-Type", "application/json; charset=utf-8")?;
    headers.set("Access-Control-Allow-Origin", "*")?;
    if let Some(secs) = max_age_secs {
        headers.set("Cache-Control", &format!("public, max-age={}", secs))?;
    }
    Ok(resp)
}
