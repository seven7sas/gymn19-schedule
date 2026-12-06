use chrono::NaiveDate;

use crate::parser::{normalize_class_key, normalize_text_key};

const MAX_DATE_OFFSET_DAYS: i64 = 14;

/// Validates an optional `YYYY-MM-DD` date string against `today_msk` within `±14` days.
pub fn validate_date(date_param: Option<&str>, today_msk: NaiveDate) -> Result<NaiveDate, String> {
    if let Some(raw_str) = date_param
        && raw_str.chars().any(char::is_control)
    {
        return Err("Parameter 'date' contains control characters".to_string());
    }

    let Some(raw) = date_param.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(today_msk);
    };

    if raw.len() != 10 {
        return Err("Invalid date format, expected YYYY-MM-DD".to_string());
    }

    let parsed = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| "Invalid calendar date".to_string())?;

    let diff = (parsed - today_msk).num_days().abs();
    if diff > MAX_DATE_OFFSET_DAYS {
        return Err(format!(
            "Date is out of allowed range (±{} days)",
            MAX_DATE_OFFSET_DAYS
        ));
    }

    Ok(parsed)
}

/// Validates `class` query parameter (1..=16 chars, no control or unexpected special chars).
pub fn validate_class_param(raw: Option<&str>) -> Result<String, String> {
    let raw_str = raw.unwrap_or("");
    if raw_str.chars().any(char::is_control) {
        return Err("Parameter 'class' contains control characters".to_string());
    }

    let trimmed = raw_str.trim();
    if trimmed.is_empty() {
        return Err("Missing required query parameter: class".to_string());
    }

    let len = trimmed.chars().count();
    if !(1..=16).contains(&len) {
        return Err("Parameter 'class' must be 1..=16 characters".to_string());
    }

    if !trimmed
        .chars()
        .all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '.')
    {
        return Err("Parameter 'class' contains invalid characters".to_string());
    }

    Ok(trimmed.to_string())
}

/// Validates `name` query parameter for `/api/teacher` (2..=64 chars, no control/unsafe chars).
pub fn validate_teacher_param(raw: Option<&str>) -> Result<String, String> {
    let raw_str = raw.unwrap_or("");
    if raw_str.chars().any(char::is_control) {
        return Err("Parameter 'name' contains control characters".to_string());
    }

    let trimmed = raw_str.trim();
    if trimmed.is_empty() {
        return Err("Missing required query parameter: name".to_string());
    }

    let len = trimmed.chars().count();
    if !(2..=64).contains(&len) {
        return Err("Parameter 'name' must be 2..=64 characters".to_string());
    }

    if !trimmed
        .chars()
        .all(|c| c.is_alphanumeric() || c == ' ' || c == '-' || c == '.')
    {
        return Err("Parameter 'name' contains invalid characters".to_string());
    }

    Ok(trimmed.to_string())
}

/// Validates optional `lesson` query parameter (`1..=12`).
pub fn validate_lesson_param(raw: Option<&str>) -> Result<Option<u8>, String> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };

    let num = trimmed
        .parse::<u8>()
        .map_err(|_| "Parameter 'lesson' must be an integer in range 1..=12".to_string())?;

    if !(1..=12).contains(&num) {
        return Err("Parameter 'lesson' must be in range 1..=12".to_string());
    }

    Ok(Some(num))
}

/// Validates optional `rev` query parameter (exact 8 ASCII hex chars `[0-9a-f]{8}`).
pub fn validate_rev_param(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };

    let bytes = trimmed.as_bytes();
    if bytes.len() != 8 || !bytes.iter().all(|b| b.is_ascii_hexdigit()) {
        return Err("Parameter 'rev' must be 8 hex characters".to_string());
    }

    Ok(Some(trimmed.to_ascii_lowercase()))
}

/// Canonical cache key for `/api/schedule`, ignoring unknown query params and case/spaces.
pub fn schedule_cache_key(class_name: &str, date: NaiveDate) -> String {
    schedule_cache_key_with_rev(class_name, date, None)
}

/// Canonical cache key for `/api/schedule` with an optional verified D1 `rev`.
pub fn schedule_cache_key_with_rev(class_name: &str, date: NaiveDate, rev: Option<&str>) -> String {
    match rev {
        Some(r) => format!(
            "https://gymn19-cache.internal/api/schedule?class={}&date={}&rev={}",
            normalize_class_key(class_name),
            date,
            r
        ),
        None => format!(
            "https://gymn19-cache.internal/api/schedule?class={}&date={}",
            normalize_class_key(class_name),
            date
        ),
    }
}

/// Canonical cache key for `/api/teacher`, ignoring unknown query params and extra spaces/case.
pub fn teacher_cache_key(teacher_name: &str, date: NaiveDate) -> String {
    format!(
        "https://gymn19-cache.internal/api/teacher?name={}&date={}",
        normalize_text_key(teacher_name).replace(' ', "_"),
        date
    )
}

/// Canonical cache key for `/api/free-rooms`, ignoring unknown query params.
pub fn free_rooms_cache_key(date: NaiveDate, lesson: Option<u8>) -> String {
    format!(
        "https://gymn19-cache.internal/api/free-rooms?date={}&lesson={}",
        date,
        lesson.map_or_else(|| "all".to_string(), |n| n.to_string())
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatsMetric {
    Wau,
    Dau,
    Total,
}

impl StatsMetric {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wau => "wau",
            Self::Dau => "dau",
            Self::Total => "total",
        }
    }

    pub fn badge_label(self) -> &'static str {
        match self {
            Self::Wau => "активных за неделю",
            Self::Dau => "активных сегодня",
            Self::Total => "пользователей",
        }
    }
}

/// Validates a UUID v4 string (36 chars, `8-4-4-4-12` hex, version `4`, variant `8/9/a/b`),
/// returning the normalized lowercase representation.
pub fn validate_uuid_v4(raw: &str) -> Result<String, String> {
    let bytes = raw.as_bytes();
    if bytes.len() != 36 {
        return Err("Parameter 'id' must be a 36-character UUID v4".to_string());
    }

    for (idx, &b) in bytes.iter().enumerate() {
        let is_hyphen_pos = matches!(idx, 8 | 13 | 18 | 23);
        if is_hyphen_pos {
            if b != b'-' {
                return Err("Parameter 'id' has invalid UUID hyphen placement".to_string());
            }
        } else if !b.is_ascii_hexdigit() {
            return Err("Parameter 'id' contains non-hex characters".to_string());
        }
    }

    if bytes[14] != b'4' {
        return Err("Parameter 'id' must be UUID version 4".to_string());
    }

    if !matches!(bytes[19], b'8' | b'9' | b'a' | b'b' | b'A' | b'B') {
        return Err("Parameter 'id' has invalid UUID v4 variant".to_string());
    }

    Ok(raw.to_ascii_lowercase())
}

/// Validates `platform` strictly as `"android"` or `"ios"`.
pub fn validate_platform(raw: &str) -> Result<&'static str, String> {
    match raw {
        "android" => Ok("android"),
        "ios" => Ok("ios"),
        _ => Err("Parameter 'platform' must be 'android' or 'ios'".to_string()),
    }
}

/// Validates optional `metric` query parameter for `/api/stats/badge` (`wau`, `dau`, `total`).
pub fn validate_stats_metric(raw: Option<&str>) -> Result<StatsMetric, String> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(StatsMetric::Wau);
    };

    match trimmed {
        "wau" => Ok(StatsMetric::Wau),
        "dau" => Ok(StatsMetric::Dau),
        "total" => Ok(StatsMetric::Total),
        _ => Err("Parameter 'metric' must be 'wau', 'dau', or 'total'".to_string()),
    }
}

/// Canonical cache key for `/api/stats/badge`, keyed only by `metric`.
pub fn stats_badge_cache_key(metric: StatsMetric) -> String {
    format!(
        "https://gymn19-cache.internal/api/stats/badge?metric={}",
        metric.as_str()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_date_window_and_calendar_dates() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();

        // Omitted -> today
        assert_eq!(validate_date(None, today).unwrap(), today);
        assert_eq!(validate_date(Some("  "), today).unwrap(), today);

        // Exact boundaries (-14 and +14) pass
        let minus_14 = NaiveDate::from_ymd_opt(2026, 11, 22).unwrap();
        let plus_14 = NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        assert_eq!(validate_date(Some("2026-11-22"), today).unwrap(), minus_14);
        assert_eq!(validate_date(Some("2026-12-20"), today).unwrap(), plus_14);

        // Outside ±14 days fail
        assert!(validate_date(Some("2026-11-21"), today).is_err());
        assert!(validate_date(Some("2026-12-21"), today).is_err());

        // Non-existent calendar dates & garbage fail
        assert!(validate_date(Some("2026-02-30"), today).is_err());
        assert!(validate_date(Some("2026-12-6"), today).is_err());
        assert!(validate_date(Some("not-a-date"), today).is_err());
    }

    #[test]
    fn validates_class_name_and_lesson() {
        assert_eq!(validate_class_param(Some(" 9а ")).unwrap(), "9а");
        assert_eq!(validate_class_param(Some("10 Матем")).unwrap(), "10 Матем");
        assert!(validate_class_param(None).is_err());
        assert!(validate_class_param(Some("   ")).is_err());
        assert!(validate_class_param(Some("12345678901234567")).is_err());
        assert!(validate_class_param(Some("9а<script>")).is_err());
        assert!(validate_class_param(Some("9а\n")).is_err());

        assert_eq!(
            validate_teacher_param(Some(" Иванова А.А. ")).unwrap(),
            "Иванова А.А."
        );
        assert!(validate_teacher_param(Some("А")).is_err());
        assert!(validate_teacher_param(Some(&"Я".repeat(65))).is_err());
        assert!(validate_teacher_param(Some("Иванов\0")).is_err());

        assert_eq!(validate_lesson_param(None).unwrap(), None);
        assert_eq!(validate_lesson_param(Some("1")).unwrap(), Some(1));
        assert_eq!(validate_lesson_param(Some("12")).unwrap(), Some(12));
        assert!(validate_lesson_param(Some("0")).is_err());
        assert!(validate_lesson_param(Some("99")).is_err());
        assert!(validate_lesson_param(Some("abc")).is_err());
    }

    #[test]
    fn normalizes_cache_keys_and_ignores_extra_params() {
        let date = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();

        let k1 = schedule_cache_key("9А", date);
        let k2 = schedule_cache_key(" 9а ", date);
        assert_eq!(k1, k2);
        assert_eq!(
            k1,
            "https://gymn19-cache.internal/api/schedule?class=9а&date=2026-12-06"
        );

        let t1 = teacher_cache_key("  Иванова   А.А. ", date);
        let t2 = teacher_cache_key("иванова а.а.", date);
        assert_eq!(t1, t2);

        let r1 = free_rooms_cache_key(date, None);
        let r2 = free_rooms_cache_key(date, Some(3));
        assert_eq!(
            r1,
            "https://gymn19-cache.internal/api/free-rooms?date=2026-12-06&lesson=all"
        );
        assert_eq!(
            r2,
            "https://gymn19-cache.internal/api/free-rooms?date=2026-12-06&lesson=3"
        );
    }

    #[test]
    fn validates_uuid_v4_and_rejects_malformed_or_injections() {
        // Valid lowercase and uppercase UUID v4
        assert_eq!(
            validate_uuid_v4("550e8400-e29b-41d4-a716-446655440000").unwrap(),
            "550e8400-e29b-41d4-a716-446655440000"
        );
        assert_eq!(
            validate_uuid_v4("550E8400-E29B-41D4-B716-446655440000").unwrap(),
            "550e8400-e29b-41d4-b716-446655440000"
        );

        // Wrong length
        assert!(validate_uuid_v4("550e8400-e29b-41d4-a716-44665544000").is_err());
        assert!(validate_uuid_v4("550e8400-e29b-41d4-a716-4466554400000").is_err());
        assert!(validate_uuid_v4("").is_err());

        // Wrong version (v1, v3, v5)
        assert!(validate_uuid_v4("550e8400-e29b-11d4-a716-446655440000").is_err());
        assert!(validate_uuid_v4("550e8400-e29b-31d4-a716-446655440000").is_err());
        assert!(validate_uuid_v4("550e8400-e29b-51d4-a716-446655440000").is_err());

        // Wrong variant (0, 7, c, f)
        assert!(validate_uuid_v4("550e8400-e29b-41d4-0716-446655440000").is_err());
        assert!(validate_uuid_v4("550e8400-e29b-41d4-c716-446655440000").is_err());

        // SQL injection / non-hex / wrong hyphens
        assert!(validate_uuid_v4("550e8400-e29b-41d4-a716-44665544';--").is_err());
        assert!(validate_uuid_v4("550e8400-e29b-41d4-a716-44665544000g").is_err());
        assert!(validate_uuid_v4("550e8400e29b-41d4-a716-4466554400000").is_err());
    }

    #[test]
    fn validates_platform_and_stats_metric() {
        assert_eq!(validate_platform("android").unwrap(), "android");
        assert_eq!(validate_platform("ios").unwrap(), "ios");
        assert!(validate_platform("Android").is_err());
        assert!(validate_platform("web").is_err());
        assert!(validate_platform("").is_err());

        assert_eq!(validate_stats_metric(None).unwrap(), StatsMetric::Wau);
        assert_eq!(validate_stats_metric(Some("")).unwrap(), StatsMetric::Wau);
        assert_eq!(
            validate_stats_metric(Some("wau")).unwrap(),
            StatsMetric::Wau
        );
        assert_eq!(
            validate_stats_metric(Some("dau")).unwrap(),
            StatsMetric::Dau
        );
        assert_eq!(
            validate_stats_metric(Some("total")).unwrap(),
            StatsMetric::Total
        );
        assert!(validate_stats_metric(Some("mau")).is_err());
        assert!(validate_stats_metric(Some("1; DROP TABLE clients")).is_err());

        assert_eq!(
            stats_badge_cache_key(StatsMetric::Dau),
            "https://gymn19-cache.internal/api/stats/badge?metric=dau"
        );
    }

    #[test]
    fn serializes_badge_response_json() {
        let badge = crate::models::BadgeResponse {
            schema_version: 1,
            label: StatsMetric::Wau.badge_label().to_string(),
            message: "42".to_string(),
            color: "8C3B3E".to_string(),
            cache_seconds: 300,
        };
        let value: serde_json::Value = serde_json::to_value(&badge).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "schemaVersion": 1,
                "label": "активных за неделю",
                "message": "42",
                "color": "8C3B3E",
                "cacheSeconds": 300
            })
        );
    }

    #[test]
    fn validates_rev_param_and_cache_key_with_rev() {
        assert_eq!(validate_rev_param(None).unwrap(), None);
        assert_eq!(validate_rev_param(Some("  ")).unwrap(), None);
        assert_eq!(
            validate_rev_param(Some("a1b2c3d4")).unwrap(),
            Some("a1b2c3d4".to_string())
        );
        assert_eq!(
            validate_rev_param(Some("DEADBEEF")).unwrap(),
            Some("deadbeef".to_string())
        );

        assert!(validate_rev_param(Some("a1b2c3d")).is_err());
        assert!(validate_rev_param(Some("a1b2c3d45")).is_err());
        assert!(validate_rev_param(Some("a1b2c3dg")).is_err());
        assert!(validate_rev_param(Some("a1b2c3d\n")).is_err());

        let date = NaiveDate::from_ymd_opt(2026, 12, 7).unwrap();
        assert_eq!(
            schedule_cache_key_with_rev("9А", date, Some("deadbeef")),
            "https://gymn19-cache.internal/api/schedule?class=9а&date=2026-12-07&rev=deadbeef"
        );
    }
}
