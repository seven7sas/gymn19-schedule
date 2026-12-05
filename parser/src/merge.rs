use chrono::{DateTime, Datelike, Duration, NaiveDate, Weekday};

use crate::models::{
    BaseLesson, BellScheduleResponse, ClassReleasesResponse, LessonItem, RoomReservationsResponse,
    ScheduleResponse, SubstitutionsResponse,
};
use crate::parser::normalize_class_key;

const NORMAL_BELL_TIMES: [(u8, &str); 14] = [
    (1, "08:00–08:45"),
    (2, "08:50–09:35"),
    (3, "09:45–10:30"),
    (4, "10:40–11:25"),
    (5, "11:40–12:25"),
    (6, "12:40–13:25"),
    (7, "13:35–14:20"),
    (8, "14:25–15:10"),
    (9, "15:15–16:00"),
    (10, "16:05–16:50"),
    (11, "16:55–17:40"),
    (12, "17:45–18:30"),
    (13, "18:35–19:20"),
    (14, "19:25–20:10"),
];

const SHORT_BELL_TIMES: [(u8, &str); 14] = [
    (1, "08:00–08:30"),
    (2, "08:35–09:05"),
    (3, "09:10–09:40"),
    (4, "09:45–10:15"),
    (5, "10:20–10:50"),
    (6, "10:55–11:25"),
    (7, "11:30–12:00"),
    (8, "12:05–12:35"),
    (9, "12:40–13:10"),
    (10, "13:15–13:45"),
    (11, "13:50–14:20"),
    (12, "14:25–14:55"),
    (13, "15:00–15:30"),
    (14, "15:35–16:05"),
];

/// Converts UTC epoch milliseconds to the current date in Moscow time (UTC+3).
pub fn moscow_today(now_millis: i64) -> NaiveDate {
    let utc = DateTime::from_timestamp_millis(now_millis).unwrap_or_default();
    (utc + Duration::hours(3)).date_naive()
}

/// Parses `YYYY-MM-DD` into a `NaiveDate`.
pub fn parse_date(date_str: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(date_str.trim(), "%Y-%m-%d")
        .map_err(|_| format!("Invalid date format '{}', expected YYYY-MM-DD", date_str))
}

/// Returns the Russian weekday name matching the HTML schedule headings.
pub fn russian_day_name(date: NaiveDate) -> &'static str {
    match date.weekday() {
        Weekday::Mon => "Понедельник",
        Weekday::Tue => "Вторник",
        Weekday::Wed => "Среда",
        Weekday::Thu => "Четверг",
        Weekday::Fri => "Пятница",
        Weekday::Sat => "Суббота",
        Weekday::Sun => "Воскресенье",
    }
}

/// Resolves the bell schedule time string for a lesson number on a specific date.
pub fn bell_time(num: u8, date_str: &str, bells: &BellScheduleResponse) -> String {
    let is_short = bells
        .overrides
        .get(date_str)
        .map(String::as_str)
        .or(bells.default.as_deref())
        == Some("short");

    let table = if is_short {
        &SHORT_BELL_TIMES
    } else {
        &NORMAL_BELL_TIMES
    };

    table
        .iter()
        .find(|&&(n, _)| n == num)
        .map(|&(_, t)| t.to_string())
        .unwrap_or_else(|| "Время не задано".to_string())
}

pub struct LiveScheduleData<'a> {
    pub substitutions: &'a SubstitutionsResponse,
    pub releases: &'a ClassReleasesResponse,
    pub bells: &'a BellScheduleResponse,
    pub reservations: &'a RoomReservationsResponse,
}

/// Merges static base lessons with substitutions, room reservations, class releases, and bell times.
pub fn merge_schedule(
    class_name: &str,
    date_str: &str,
    day_name: &str,
    base_lessons: Vec<BaseLesson>,
    live: LiveScheduleData<'_>,
) -> ScheduleResponse {
    let substitutions = live.substitutions;
    let releases = live.releases;
    let bells = live.bells;
    let reservations = live.reservations;
    let target_key = normalize_class_key(class_name);

    let mut lessons: Vec<LessonItem> = base_lessons
        .into_iter()
        .map(|b| LessonItem {
            num: b.num,
            subject: b.subject,
            room: b.room,
            time: String::new(),
            replaced: false,
            note: None,
        })
        .collect();

    // 1. Check class releases first (if whole day released, we can return empty early)
    let matching_releases: Vec<_> = releases
        .releases
        .iter()
        .filter(|r| r.date == date_str && normalize_class_key(&r.class_name) == target_key)
        .collect();

    if matching_releases
        .iter()
        .any(|r| r.lessons.as_ref().is_none_or(|l| l.is_empty()))
    {
        return ScheduleResponse {
            class_name: class_name.to_string(),
            date: date_str.to_string(),
            day_name: day_name.to_string(),
            lessons: Vec::new(),
        };
    }

    // 2. Filter substitutions for this class and date
    let matching_subs: Vec<_> = substitutions
        .substitutions
        .iter()
        .filter(|s| s.date == date_str && s.matches_class(&target_key, normalize_class_key))
        .collect();

    // Handle lesson number swaps / moves (effective_lesson != lesson)
    for sub in &matching_subs {
        let eff = sub.effective_lesson();
        if eff != sub.lesson && eff > 0 {
            let src_idx = lessons.iter().position(|l| l.num == sub.lesson);
            let dst_idx = lessons.iter().position(|l| l.num == eff);
            match (src_idx, dst_idx) {
                (Some(si), Some(di)) => {
                    let src_subj = lessons[si].subject.clone();
                    let src_room = lessons[si].room.clone();
                    lessons[si].subject = lessons[di].subject.clone();
                    lessons[si].room = lessons[di].room.clone();
                    lessons[di].subject = src_subj;
                    lessons[di].room = src_room;
                    lessons[si].replaced = true;
                    lessons[di].replaced = true;
                }
                (Some(si), None) => {
                    let src_subj = std::mem::take(&mut lessons[si].subject);
                    let src_room = std::mem::take(&mut lessons[si].room);
                    lessons[si].replaced = false;
                    lessons.push(LessonItem {
                        num: eff,
                        subject: src_subj,
                        room: src_room,
                        time: String::new(),
                        replaced: true,
                        note: None,
                    });
                }
                _ => {}
            }
        }
    }

    // Apply each substitution to its effective lesson slot
    for sub in &matching_subs {
        let target_num = sub.effective_lesson();
        if target_num == 0 {
            continue;
        }

        let item = find_or_insert_lesson(&mut lessons, target_num);

        if sub.replacement_type == "group-move" || !sub.group_moves.is_empty() {
            let subjects: Vec<&str> = sub
                .group_moves
                .iter()
                .map(|m| m.subject.trim())
                .filter(|s| !s.is_empty())
                .collect();
            let rooms: Vec<&str> = sub
                .group_moves
                .iter()
                .map(|m| m.room.trim())
                .filter(|s| !s.is_empty())
                .collect();
            if !subjects.is_empty() {
                item.subject = subjects.join(" / ");
            }
            if !rooms.is_empty() {
                item.room = rooms.join(" / ");
            }
            item.replaced = true;
            item.note = Some("Уроки подгрупп перенесены".to_string());
            continue;
        }

        match sub.replacement_type.as_str() {
            "late" => {
                item.replaced = true;
                let note = non_empty(&sub.reason)
                    .or_else(|| non_empty(&sub.replacement_teacher))
                    .unwrap_or_else(|| {
                        let arrival = sub.arrival_lesson.unwrap_or(sub.lesson.saturating_add(1));
                        format!("Приходят к {}-му уроку", arrival)
                    });
                item.note = Some(note);
            }
            "window" => {
                item.replaced = true;
                item.subject = "Окно".to_string();
                item.room.clear();
                item.note = non_empty(&sub.reason);
            }
            "home" => {
                item.replaced = true;
                item.subject = "Уходят домой".to_string();
                item.room.clear();
                item.note = non_empty(&sub.reason);
            }
            "unresolved" => {
                item.replaced = true;
                item.note =
                    Some(non_empty(&sub.reason).unwrap_or_else(|| "Требуется замена".to_string()));
            }
            "teacher" | "" => {
                item.replaced = true;
                if let Some(subj) = non_empty(&sub.replacement_subject) {
                    item.subject = subj;
                }
                if let Some(room) = non_empty(&sub.room) {
                    item.room = room;
                }
                item.note = non_empty(&sub.replacement_teacher)
                    .map(|t| format!("Замена: {}", t))
                    .or_else(|| non_empty(&sub.reason));
            }
            _ => {
                item.replaced = true;
                item.note = non_empty(&sub.reason).or_else(|| non_empty(&sub.replacement_teacher));
            }
        }
    }

    // 3. Apply room reservations / moves
    for res in reservations
        .reservations
        .iter()
        .filter(|r| r.date == date_str)
    {
        for mv in &res.moves {
            if mv.has_action() {
                continue;
            }
            let Some(lesson_num) = mv.lesson else {
                continue;
            };
            let applies = mv
                .class_names
                .as_ref()
                .is_some_and(|names| names.iter().any(|c| normalize_class_key(c) == target_key));
            if !applies {
                continue;
            }

            if let Some(item) = lessons.iter_mut().find(|l| l.num == lesson_num)
                && let Some(to_room) = mv.to_room.as_deref().and_then(non_empty)
            {
                item.room = to_room;
                item.replaced = true;
                if item.note.is_none() {
                    let note = if res.title.trim().is_empty() {
                        "Перенос кабинета".to_string()
                    } else {
                        format!("Перенос кабинета ({})", res.title.trim())
                    };
                    item.note = Some(note);
                }
            }
        }
    }

    // 4. Remove specific lessons from partial class releases
    for rel in matching_releases {
        if let Some(ref nums) = rel.lessons {
            lessons.retain(|l| !nums.contains(&l.num));
        }
    }

    // 5. Filter out empty slots, sort by lesson number, and fill bell times
    lessons
        .retain(|l| l.replaced || !l.subject.is_empty() || !l.room.is_empty() || l.note.is_some());
    lessons.sort_by_key(|l| l.num);
    for lesson in &mut lessons {
        lesson.time = bell_time(lesson.num, date_str, bells);
    }

    ScheduleResponse {
        class_name: class_name.to_string(),
        date: date_str.to_string(),
        day_name: day_name.to_string(),
        lessons,
    }
}

fn find_or_insert_lesson(lessons: &mut Vec<LessonItem>, num: u8) -> &mut LessonItem {
    if let Some(idx) = lessons.iter().position(|l| l.num == num) {
        return &mut lessons[idx];
    }
    lessons.push(LessonItem {
        num,
        subject: String::new(),
        room: String::new(),
        time: String::new(),
        replaced: false,
        note: None,
    });
    let idx = lessons.len() - 1;
    &mut lessons[idx]
}

fn non_empty(s: &str) -> Option<String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse_class_schedule_page;

    #[test]
    fn merges_real_substitutions_fixture_for_7i2_and_7l1() {
        let subs: SubstitutionsResponse =
            serde_json::from_slice(include_bytes!("../tests/fixtures/substitutions.json")).unwrap();
        let bells: BellScheduleResponse =
            serde_json::from_slice(include_bytes!("../tests/fixtures/bell-schedule.json")).unwrap();
        let releases: ClassReleasesResponse =
            serde_json::from_slice(include_bytes!("../tests/fixtures/class-releases.json"))
                .unwrap();
        let reservations: RoomReservationsResponse =
            serde_json::from_slice(include_bytes!("../tests/fixtures/room-reservations.json"))
                .unwrap();

        let base = vec![
            BaseLesson {
                num: 1,
                subject: "Физика".to_string(),
                room: "212".to_string(),
            },
            BaseLesson {
                num: 2,
                subject: "Алгебра".to_string(),
                room: "304".to_string(),
            },
        ];

        let merged = merge_schedule(
            "7и2",
            "2026-12-05",
            "Суббота",
            base,
            LiveScheduleData {
                substitutions: &subs,
                releases: &releases,
                bells: &bells,
                reservations: &reservations,
            },
        );

        assert_eq!(merged.class_name, "7и2");
        assert_eq!(merged.lessons.len(), 2);
        assert!(merged.lessons[0].replaced);
        assert_eq!(
            merged.lessons[0].note.as_deref(),
            Some("Приходят ко второму")
        );
        assert_eq!(merged.lessons[0].time, "08:00–08:45");
        assert!(!merged.lessons[1].replaced);
    }

    #[test]
    fn resolves_moscow_date_and_short_bells() {
        // 2026-12-05 22:00 UTC -> 2026-12-06 01:00 MSK (Sunday)
        let utc_millis = chrono::NaiveDate::from_ymd_opt(2026, 12, 5)
            .unwrap()
            .and_hms_opt(22, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis();
        let msk = moscow_today(utc_millis);
        assert_eq!(msk.to_string(), "2026-12-06");
        assert_eq!(russian_day_name(msk), "Воскресенье");

        let mut bells = BellScheduleResponse::default();
        bells
            .overrides
            .insert("2026-12-05".to_string(), "short".to_string());
        assert_eq!(bell_time(1, "2026-12-05", &bells), "08:00–08:30");
        assert_eq!(bell_time(1, "2026-12-06", &bells), "08:00–08:45");
    }

    #[test]
    fn parses_and_merges_9i_monday_with_release() {
        let raw = include_bytes!("../tests/fixtures/classes-index7.html");
        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(raw);
        let (name, base) = parse_class_schedule_page(&decoded, "9и", "Понедельник").unwrap();
        let initial_count = base.len();
        assert!(initial_count >= 3);

        let releases = ClassReleasesResponse {
            releases: vec![crate::models::ClassRelease {
                class_name: "9и".to_string(),
                date: "2026-12-07".to_string(),
                lessons: Some(vec![1]),
                reason: Some("Мероприятие".to_string()),
            }],
        };
        let merged = merge_schedule(
            &name,
            "2026-12-07",
            "Понедельник",
            base,
            LiveScheduleData {
                substitutions: &SubstitutionsResponse::default(),
                releases: &releases,
                bells: &BellScheduleResponse::default(),
                reservations: &RoomReservationsResponse::default(),
            },
        );
        assert_eq!(merged.lessons.len(), initial_count - 1);
        assert!(merged.lessons.iter().all(|l| l.num != 1));
    }

    #[test]
    fn moves_lesson_to_missing_slot_and_clears_old() {
        let base = vec![
            BaseLesson {
                num: 1,
                subject: "История".to_string(),
                room: "205".to_string(),
            },
            BaseLesson {
                num: 2,
                subject: "Биология".to_string(),
                room: "301".to_string(),
            },
        ];
        let subs = SubstitutionsResponse {
            substitutions: vec![crate::models::Substitution {
                date: "2026-12-05".to_string(),
                lesson: 1,
                replacement_lesson: Some(6),
                class_names: vec!["9а".to_string()],
                replacement_type: "teacher".to_string(),
                replacement_teacher: "Иванов И.".to_string(),
                ..Default::default()
            }],
        };

        let merged = merge_schedule(
            "9а",
            "2026-12-05",
            "Суббота",
            base,
            LiveScheduleData {
                substitutions: &subs,
                releases: &ClassReleasesResponse::default(),
                bells: &BellScheduleResponse::default(),
                reservations: &RoomReservationsResponse::default(),
            },
        );

        // Slot 1 should be removed because it was moved away and left empty
        assert_eq!(merged.lessons.len(), 2);
        assert_eq!(merged.lessons[0].num, 2);
        assert_eq!(merged.lessons[0].subject, "Биология");
        assert_eq!(merged.lessons[1].num, 6);
        assert_eq!(merged.lessons[1].subject, "История");
        assert_eq!(merged.lessons[1].room, "205");
        assert!(merged.lessons[1].replaced);
        assert_eq!(merged.lessons[1].note.as_deref(), Some("Замена: Иванов И."));
    }

    #[test]
    fn filters_out_empty_first_lessons() {
        let base = vec![
            BaseLesson {
                num: 1,
                subject: String::new(),
                room: String::new(),
            },
            BaseLesson {
                num: 2,
                subject: String::new(),
                room: String::new(),
            },
            BaseLesson {
                num: 3,
                subject: "Физика".to_string(),
                room: "212".to_string(),
            },
        ];

        let merged = merge_schedule(
            "10а",
            "2026-12-05",
            "Суббота",
            base,
            LiveScheduleData {
                substitutions: &SubstitutionsResponse::default(),
                releases: &ClassReleasesResponse::default(),
                bells: &BellScheduleResponse::default(),
                reservations: &RoomReservationsResponse::default(),
            },
        );

        assert_eq!(merged.lessons.len(), 1);
        assert_eq!(merged.lessons[0].num, 3);
        assert_eq!(merged.lessons[0].subject, "Физика");
    }
}
