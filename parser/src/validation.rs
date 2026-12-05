use chrono::NaiveDate;

use crate::parser::{normalize_class_key, normalize_text_key};

const MAX_DATE_OFFSET_DAYS: i64 = 14;

/// Validates an optional `YYYY-MM-DD` date string against `today_msk` within `±14` days.
pub fn validate_date(date_param: Option<&str>, today_msk: NaiveDate) -> Result<NaiveDate, String> {
    let Some(raw) = date_param.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(today_msk);
    };

    if raw.len() != 10 {
        return Err(format!(
            "Invalid date format '{}', expected YYYY-MM-DD",
            raw
        ));
    }

    let parsed = NaiveDate::parse_from_str(raw, "%Y-%m-%d")
        .map_err(|_| format!("Invalid calendar date '{}'", raw))?;

    let diff = (parsed - today_msk).num_days().abs();
    if diff > MAX_DATE_OFFSET_DAYS {
        return Err(format!(
            "Date '{}' is out of allowed range (±{} days)",
            raw, MAX_DATE_OFFSET_DAYS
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

/// Canonical cache key for `/api/schedule`, ignoring unknown query params and case/spaces.
pub fn schedule_cache_key(class_name: &str, date: NaiveDate) -> String {
    format!(
        "https://gymn19-cache.internal/api/schedule?class={}&date={}",
        normalize_class_key(class_name),
        date
    )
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
}
