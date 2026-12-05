pub mod merge;
pub mod models;
pub mod parser;

use std::collections::{BTreeMap, HashMap};

use futures_util::future::{try_join_all, try_join4};
use serde::de::DeserializeOwned;
use worker::*;

use crate::merge::{
    LiveScheduleData, compute_free_rooms, merge_schedule, merge_teacher_schedule, moscow_today,
    parse_date, russian_day_name,
};
use crate::models::{
    BellScheduleResponse, ClassReleasesResponse, ErrorResponse, RoomReservationsResponse, RoomSlot,
    SubstitutionsResponse, TeacherBaseLesson,
};
use crate::parser::{
    extract_index_pages, find_class_file, normalize_class_key, normalize_text_key,
    parse_class_schedule_page, parse_classes_index, parse_rooms_pages, parse_teachers_pages,
};

const UPSTREAM_BASE: &str = "https://rasp.gymn19.ru";
const HTML_CACHE_TTL_SECS: u32 = 21_600; // 6 hours
const API_CACHE_TTL_SECS: u32 = 600; // 10 minutes

#[event(fetch)]
async fn main(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    Router::new()
        .get_async("/", handle_schedule)
        .get_async("/api/schedule", handle_schedule)
        .get_async("/api/classes", handle_classes)
        .get_async("/api/teachers", handle_teachers)
        .get_async("/api/teacher", handle_teacher)
        .get_async("/api/free-rooms", handle_free_rooms)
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

    let raw_name = match name_param {
        Some(n) if !n.trim().is_empty() => n,
        _ => return json_error(400, "Missing required query parameter: name"),
    };

    let target_date = match date_param {
        Some(d) if !d.trim().is_empty() => match parse_date(&d) {
            Ok(parsed) => parsed,
            Err(msg) => return json_error(400, &msg),
        },
        _ => moscow_today(Date::now().as_millis() as i64),
    };

    let date_str = target_date.to_string();
    let day_name = russian_day_name(target_date);
    let name_key = normalize_text_key(&raw_name);

    let cache = Cache::default();
    let cache_key = format!(
        "https://gymn19-cache.internal/api/teacher?name={}&date={}",
        name_key.replace(' ', "_"),
        date_str
    );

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
    let mut lesson_param: Option<u8> = None;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "date" => date_param = Some(v.into_owned()),
            "lesson" if !v.trim().is_empty() => match v.trim().parse::<u8>() {
                Ok(n) if n > 0 => lesson_param = Some(n),
                _ => return json_error(400, "Invalid lesson number"),
            },
            _ => {}
        }
    }

    let target_date = match date_param {
        Some(d) if !d.trim().is_empty() => match parse_date(&d) {
            Ok(parsed) => parsed,
            Err(msg) => return json_error(400, &msg),
        },
        _ => moscow_today(Date::now().as_millis() as i64),
    };

    let date_str = target_date.to_string();
    let day_name = russian_day_name(target_date);
    let cache = Cache::default();
    let cache_key = format!(
        "https://gymn19-cache.internal/api/free-rooms?date={}&lesson={}",
        date_str,
        lesson_param.map_or_else(|| "all".to_string(), |n| n.to_string())
    );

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

    let raw_class = match class_param {
        Some(c) if !c.trim().is_empty() => c,
        _ => return json_error(400, "Missing required query parameter: class"),
    };

    let target_date = match date_param {
        Some(d) if !d.trim().is_empty() => match parse_date(&d) {
            Ok(parsed) => parsed,
            Err(msg) => return json_error(400, &msg),
        },
        _ => moscow_today(Date::now().as_millis() as i64),
    };

    let date_str = target_date.to_string();
    let day_name = russian_day_name(target_date);
    let class_key = normalize_class_key(&raw_class);

    let cache = Cache::default();
    let response_cache_key = format!(
        "https://gymn19-cache.internal/api/schedule?class={}&date={}",
        class_key, date_str
    );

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
        (raw_class.trim().to_string(), Vec::new())
    } else {
        parse_class_schedule_page(&page_html, &raw_class, day_name)
            .unwrap_or_else(|| (raw_class.trim().to_string(), Vec::new()))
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
