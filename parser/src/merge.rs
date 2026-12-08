use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Datelike, Duration, NaiveDate, Weekday};

use crate::models::{
    BaseLesson, BellScheduleResponse, ClassReleasesResponse, FreeRoomsByLesson, FreeRoomsResponse,
    LessonItem, RoomReservationsResponse, RoomSlot, ScheduleResponse, Substitution,
    SubstitutionsResponse, TeacherBaseLesson, TeacherLessonItem, TeacherScheduleResponse,
};
use crate::parser::{normalize_class_key, normalize_text_key};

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

/// Expands unresolved teacher `absences` into synthetic `replacementType = "unresolved"` substitutions
/// for slots that do not yet have an explicit substitution (mirrors `rasp.gymn19.ru/app.js`).
pub fn expand_substitutions_with_absences(
    date_str: &str,
    day_name: &str,
    live_subs: &SubstitutionsResponse,
    teachers_map: &BTreeMap<String, HashMap<String, Vec<TeacherBaseLesson>>>,
) -> SubstitutionsResponse {
    if live_subs.absences.is_empty() || day_name == "Воскресенье" {
        return live_subs.clone();
    }

    let mut combined = live_subs.substitutions.clone();

    for absence in &live_subs.absences {
        if absence.date_from.as_str() > date_str || absence.date_to.as_str() < date_str {
            continue;
        }
        let absent_key = normalize_text_key(&absence.absent_teacher);
        if absent_key.is_empty() {
            continue;
        }

        let Some((_, day_map)) = teachers_map
            .iter()
            .find(|(k, _)| normalize_text_key(k) == absent_key)
        else {
            continue;
        };
        let Some(day_lessons) = day_map.get(day_name) else {
            continue;
        };

        for slot in day_lessons {
            if !absence.covers_slot(date_str, slot.num) {
                continue;
            }
            let already_handled = combined.iter().any(|r| {
                r.date == date_str
                    && r.lesson == slot.num
                    && normalize_text_key(&r.absent_teacher) == absent_key
            });
            if already_handled {
                continue;
            }

            let class_names: Vec<String> = slot
                .class_name
                .split(['/', ',', ';'])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
            if class_names.is_empty() {
                continue;
            }

            let reason = match non_empty(&absence.absence_reason) {
                Some(r) => format!("Требуется замена · {}", r),
                None => "Требуется замена".to_string(),
            };

            combined.push(Substitution {
                date: date_str.to_string(),
                day: day_name.to_string(),
                lesson: slot.num,
                class_names,
                room: slot.room.clone(),
                absent_teacher: absence.absent_teacher.clone(),
                replacement_type: "unresolved".to_string(),
                reason,
                ..Default::default()
            });
        }
    }

    SubstitutionsResponse {
        substitutions: combined,
        absences: live_subs.absences.clone(),
    }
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
            cancelled: false,
            note: None,
        })
        .collect();

    let matching_releases: Vec<_> = releases
        .releases
        .iter()
        .filter(|r| r.date == date_str && normalize_class_key(&r.class_name) == target_key)
        .collect();

    let full_day_release = matching_releases
        .iter()
        .find(|r| r.lessons.as_ref().is_none_or(|l| l.is_empty()));

    if let Some(rel) = full_day_release {
        let reason_text = rel
            .reason
            .as_deref()
            .and_then(non_empty)
            .unwrap_or_else(|| "Освобождение класса".to_string());

        for lesson in &mut lessons {
            lesson.cancelled = true;
            lesson.replaced = true;
            lesson.note = Some(reason_text.clone());
            lesson.time = bell_time(lesson.num, date_str, bells);
        }

        return ScheduleResponse {
            class_name: class_name.to_string(),
            date: date_str.to_string(),
            day_name: day_name.to_string(),
            release_reason: Some(reason_text),
            lessons,
        };
    }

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
                        cancelled: false,
                        note: None,
                    });
                }
                _ => {}
            }
        }
    }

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
                let arrival = sub.arrival_lesson.unwrap_or(sub.lesson.saturating_add(1));
                let is_partial = sub.partial_arrival == Some(true);
                item.replaced = true;
                if !is_partial && arrival > target_num {
                    item.cancelled = true;
                }
                let note = non_empty(&sub.reason)
                    .or_else(|| non_empty(&sub.replacement_teacher))
                    .unwrap_or_else(|| {
                        if is_partial {
                            format!(
                                "Группа {} приходит к {}-му уроку",
                                sub.absent_teacher.trim(),
                                arrival
                            )
                        } else {
                            format!("Приходят к {}-му уроку", arrival)
                        }
                    });
                item.note = Some(note);
            }
            "window" => {
                item.replaced = true;
                if sub.partial_dismissal == Some(true) {
                    item.note =
                        non_empty(&sub.reason).or_else(|| Some("Подгруппа отпущена".to_string()));
                } else {
                    item.subject = "Окно".to_string();
                    item.room.clear();
                    item.note = non_empty(&sub.reason);
                }
            }
            "home" => {
                item.replaced = true;
                item.cancelled = true;
                item.note = non_empty(&sub.reason).or_else(|| Some("Уходят домой".to_string()));
            }
            "unresolved" => {
                item.replaced = true;
                let note = match non_empty(&sub.reason) {
                    Some(r) if r.to_lowercase().contains("замен") => r,
                    Some(r) => format!("Требуется замена · {}", r),
                    None => "Требуется замена".to_string(),
                };
                item.note = Some(note);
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

    // Partial class releases mark specific lessons as cancelled instead of deleting them
    for rel in &matching_releases {
        if let Some(ref nums) = rel.lessons {
            let reason_text = rel
                .reason
                .as_deref()
                .and_then(non_empty)
                .unwrap_or_else(|| "Урок отменён".to_string());
            for lesson in &mut lessons {
                if nums.contains(&lesson.num) {
                    lesson.cancelled = true;
                    lesson.replaced = true;
                    lesson.note = Some(reason_text.clone());
                }
            }
        }
    }

    lessons.retain(|l| {
        l.replaced || l.cancelled || !l.subject.is_empty() || !l.room.is_empty() || l.note.is_some()
    });
    lessons.sort_by_key(|l| l.num);
    for lesson in &mut lessons {
        lesson.time = bell_time(lesson.num, date_str, bells);
    }

    ScheduleResponse {
        class_name: class_name.to_string(),
        date: date_str.to_string(),
        day_name: day_name.to_string(),
        release_reason: None,
        lessons,
    }
}

/// Builds a teacher's schedule for a date, merging room-derived subjects, substitutions, and room moves.
pub fn merge_teacher_schedule(
    teacher_name: &str,
    date_str: &str,
    day_name: &str,
    base_lessons: Vec<TeacherBaseLesson>,
    rooms_map: &BTreeMap<String, HashMap<String, Vec<RoomSlot>>>,
    live: LiveScheduleData<'_>,
) -> TeacherScheduleResponse {
    let teacher_key = normalize_text_key(teacher_name);

    // Build (lesson_num, class_key) -> subject lookup from rooms dataset
    let mut subject_lookup: HashMap<u8, String> = HashMap::new();
    for day_map in rooms_map.values() {
        if let Some(slots) = day_map.get(day_name) {
            for slot in slots {
                if normalize_text_key(&slot.teacher) == teacher_key && !slot.subject.is_empty() {
                    subject_lookup.insert(slot.num, slot.subject.clone());
                }
            }
        }
    }

    let mut lessons: Vec<TeacherLessonItem> = base_lessons
        .into_iter()
        .map(|b| TeacherLessonItem {
            num: b.num,
            time: String::new(),
            class_name: b.class_name,
            subject: subject_lookup.get(&b.num).cloned().unwrap_or_default(),
            room: b.room,
            replaced: false,
            cancelled: false,
            note: None,
        })
        .collect();

    // Apply substitutions where this teacher is absent or replacing someone
    for sub in live
        .substitutions
        .substitutions
        .iter()
        .filter(|s| s.date == date_str)
    {
        if normalize_text_key(&sub.absent_teacher) == teacher_key
            && let Some(item) = lessons.iter_mut().find(|l| l.num == sub.lesson)
        {
            item.cancelled = true;
            item.replaced = true;
            item.note = non_empty(&sub.reason)
                .or_else(|| non_empty(&sub.replacement_teacher))
                .or_else(|| Some("Отсутствует".to_string()));
        }

        if sub.replacement_type == "teacher"
            && normalize_text_key(&sub.replacement_teacher) == teacher_key
        {
            let eff = sub.effective_lesson();
            if eff > 0 {
                let class_label = if !sub.class_names.is_empty() {
                    sub.class_names.join(", ")
                } else {
                    sub.class_name.clone().unwrap_or_default()
                };
                let subj = non_empty(&sub.replacement_subject)
                    .or_else(|| non_empty(&sub.subject))
                    .unwrap_or_default();
                let room = non_empty(&sub.room).unwrap_or_default();
                let note = Some(format!("Замена вместо {}", sub.absent_teacher));

                if let Some(existing) = lessons.iter_mut().find(|l| l.num == eff) {
                    existing.class_name = class_label;
                    if !subj.is_empty() {
                        existing.subject = subj;
                    }
                    if !room.is_empty() {
                        existing.room = room;
                    }
                    existing.replaced = true;
                    existing.cancelled = false;
                    existing.note = note;
                } else {
                    lessons.push(TeacherLessonItem {
                        num: eff,
                        time: String::new(),
                        class_name: class_label,
                        subject: subj,
                        room,
                        replaced: true,
                        cancelled: false,
                        note,
                    });
                }
            }
        }
    }

    // Check class releases affecting this teacher's classes
    for lesson in &mut lessons {
        let classes: Vec<&str> = lesson
            .class_name
            .split(['/', ',', ';'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if !classes.is_empty()
            && classes.iter().all(|c| {
                is_class_released_for_lesson(live.releases, date_str, c, lesson.num).is_some()
            })
        {
            lesson.cancelled = true;
            lesson.replaced = true;
            if lesson.note.is_none() {
                lesson.note = Some("Класс освобождён".to_string());
            }
        }
    }

    // Apply room reservations
    for res in live
        .reservations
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
            if let Some(item) = lessons.iter_mut().find(|l| l.num == lesson_num) {
                let matches_class = mv.class_names.as_ref().is_some_and(|names| {
                    names.iter().any(|c| {
                        item.class_name
                            .split(['/', ',', ';'])
                            .any(|lc| normalize_class_key(lc) == normalize_class_key(c))
                    })
                });
                if matches_class && let Some(to_room) = mv.to_room.as_deref().and_then(non_empty) {
                    item.room = to_room;
                    item.replaced = true;
                }
            }
        }
    }

    lessons.sort_by_key(|l| l.num);
    for l in &mut lessons {
        l.time = bell_time(l.num, date_str, live.bells);
    }

    TeacherScheduleResponse {
        teacher_name: teacher_name.to_string(),
        date: date_str.to_string(),
        day_name: day_name.to_string(),
        lessons,
    }
}

/// Computes free rooms per lesson (1..=max_lesson) accounting for releases, cancellations, and room moves.
pub fn compute_free_rooms(
    date_str: &str,
    day_name: &str,
    rooms_map: &BTreeMap<String, HashMap<String, Vec<RoomSlot>>>,
    live: LiveScheduleData<'_>,
    lesson_filter: Option<u8>,
) -> FreeRoomsResponse {
    let total_rooms = rooms_map.len();
    let max_lesson = rooms_map
        .values()
        .filter_map(|d| d.get(day_name))
        .flat_map(|slots| slots.iter().map(|s| s.num))
        .max()
        .unwrap_or(8)
        .max(8);

    let mut by_lesson = Vec::new();
    let range: Vec<u8> = if let Some(n) = lesson_filter {
        vec![n]
    } else {
        (1..=max_lesson).collect()
    };

    for num in range {
        let mut busy_rooms: BTreeSet<String> = BTreeSet::new();

        for (room_name, day_map) in rooms_map {
            let Some(slots) = day_map.get(day_name) else {
                continue;
            };
            let Some(slot) = slots.iter().find(|s| s.num == num && s.raw_occupied) else {
                continue;
            };

            let all_released = !slot.class_names.is_empty()
                && slot.class_names.iter().all(|c| {
                    is_class_released_for_lesson(live.releases, date_str, c, num).is_some()
                });
            if all_released {
                continue;
            }

            let cancelled_by_sub = !slot.teacher.is_empty()
                && live.substitutions.substitutions.iter().any(|s| {
                    s.date == date_str
                        && s.lesson == num
                        && normalize_text_key(&s.absent_teacher)
                            == normalize_text_key(&slot.teacher)
                        && matches!(s.replacement_type.as_str(), "window" | "home" | "late")
                });
            if cancelled_by_sub {
                continue;
            }

            let moved_out = live
                .reservations
                .reservations
                .iter()
                .filter(|r| r.date == date_str)
                .flat_map(|r| r.moves.iter())
                .any(|mv| {
                    !mv.has_action()
                        && mv.lesson == Some(num)
                        && mv.from_room.as_deref().is_some_and(|fr| {
                            normalize_text_key(fr) == normalize_text_key(room_name)
                        })
                        && mv.to_room.as_deref().is_some_and(|tr| {
                            normalize_text_key(tr) != normalize_text_key(room_name)
                        })
                });
            if moved_out {
                continue;
            }

            busy_rooms.insert(normalize_text_key(room_name));
        }

        // Rooms occupied via substitutions or room-reservations moves
        for sub in live.substitutions.substitutions.iter().filter(|s| {
            s.date == date_str && s.effective_lesson() == num && s.replacement_type == "teacher"
        }) {
            if let Some(room) = non_empty(&sub.room) {
                busy_rooms.insert(normalize_text_key(&room));
            }
        }
        for res in live
            .reservations
            .reservations
            .iter()
            .filter(|r| r.date == date_str)
        {
            for mv in &res.moves {
                if !mv.has_action()
                    && mv.lesson == Some(num)
                    && let Some(to_room) = mv.to_room.as_deref().and_then(non_empty)
                {
                    busy_rooms.insert(normalize_text_key(&to_room));
                }
            }
        }

        let free_rooms: Vec<String> = rooms_map
            .keys()
            .filter(|r| !busy_rooms.contains(&normalize_text_key(r)))
            .cloned()
            .collect();
        let busy_count = total_rooms.saturating_sub(free_rooms.len());

        by_lesson.push(FreeRoomsByLesson {
            num,
            time: bell_time(num, date_str, live.bells),
            free_rooms,
            busy_count,
        });
    }

    FreeRoomsResponse {
        date: date_str.to_string(),
        day_name: day_name.to_string(),
        total_rooms,
        by_lesson,
    }
}

fn is_class_released_for_lesson(
    releases: &ClassReleasesResponse,
    date_str: &str,
    class_name: &str,
    lesson_num: u8,
) -> Option<String> {
    let key = normalize_class_key(class_name);
    for rel in &releases.releases {
        if rel.date == date_str && normalize_class_key(&rel.class_name) == key {
            let matches = rel
                .lessons
                .as_ref()
                .is_none_or(|nums| nums.is_empty() || nums.contains(&lesson_num));
            if matches {
                return Some(
                    rel.reason
                        .as_deref()
                        .and_then(non_empty)
                        .unwrap_or_else(|| "Освобождение класса".to_string()),
                );
            }
        }
    }
    None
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
        cancelled: false,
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
    use crate::parser::{parse_class_schedule_page, parse_rooms_pages};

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
        assert!(merged.lessons[0].cancelled);
        assert_eq!(
            merged.lessons[0].note.as_deref(),
            Some("Приходят ко второму")
        );
        assert_eq!(merged.lessons[0].time, "08:00–08:45");
        assert!(!merged.lessons[1].replaced);
    }

    #[test]
    fn resolves_moscow_date_and_short_bells() {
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
    fn marks_partial_and_full_day_class_releases_as_cancelled() {
        let raw = include_bytes!("../tests/fixtures/classes-index7.html");
        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(raw);
        let (name, base) = parse_class_schedule_page(&decoded, "9и", "Понедельник").unwrap();
        let initial_count = base.len();
        assert!(initial_count >= 3);

        // Partial release keeps lesson 1 with cancelled = true
        let partial_releases = ClassReleasesResponse {
            releases: vec![crate::models::ClassRelease {
                class_name: "9и".to_string(),
                date: "2026-12-07".to_string(),
                lessons: Some(vec![1]),
                reason: Some("Мероприятие".to_string()),
            }],
        };
        let merged_partial = merge_schedule(
            &name,
            "2026-12-07",
            "Понедельник",
            base.clone(),
            LiveScheduleData {
                substitutions: &SubstitutionsResponse::default(),
                releases: &partial_releases,
                bells: &BellScheduleResponse::default(),
                reservations: &RoomReservationsResponse::default(),
            },
        );
        assert_eq!(merged_partial.lessons.len(), initial_count);
        assert!(merged_partial.release_reason.is_none());
        assert!(merged_partial.lessons[0].cancelled);
        assert_eq!(
            merged_partial.lessons[0].note.as_deref(),
            Some("Мероприятие")
        );

        // Full-day release keeps all lessons cancelled and populates release_reason
        let full_releases = ClassReleasesResponse {
            releases: vec![crate::models::ClassRelease {
                class_name: "9и".to_string(),
                date: "2026-12-07".to_string(),
                lessons: None,
                reason: Some("Экскурсия".to_string()),
            }],
        };
        let merged_full = merge_schedule(
            &name,
            "2026-12-07",
            "Понедельник",
            base,
            LiveScheduleData {
                substitutions: &SubstitutionsResponse::default(),
                releases: &full_releases,
                bells: &BellScheduleResponse::default(),
                reservations: &RoomReservationsResponse::default(),
            },
        );
        assert_eq!(merged_full.lessons.len(), initial_count);
        assert_eq!(merged_full.release_reason.as_deref(), Some("Экскурсия"));
        assert!(
            merged_full
                .lessons
                .iter()
                .all(|l| l.cancelled && l.replaced)
        );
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
            ..Default::default()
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

        assert_eq!(merged.lessons.len(), 2);
        assert_eq!(merged.lessons[0].num, 2);
        assert_eq!(merged.lessons[1].num, 6);
        assert_eq!(merged.lessons[1].subject, "История");
        assert!(merged.lessons[1].replaced);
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
    }

    #[test]
    fn computes_free_rooms_from_real_fixture() {
        let raw = include_bytes!("../tests/fixtures/rooms-index.html");
        let (decoded, _, _) = encoding_rs::WINDOWS_1251.decode(raw);
        let rooms = parse_rooms_pages(&[decoded.into_owned()]);

        let free = compute_free_rooms(
            "2026-12-07",
            "Понедельник",
            &rooms,
            LiveScheduleData {
                substitutions: &SubstitutionsResponse::default(),
                releases: &ClassReleasesResponse::default(),
                bells: &BellScheduleResponse::default(),
                reservations: &RoomReservationsResponse::default(),
            },
            Some(1),
        );

        assert_eq!(free.by_lesson.len(), 1);
        assert_eq!(free.total_rooms, rooms.len());
        // Room 101 is occupied on Monday lesson 1 by 1а
        assert!(!free.by_lesson[0].free_rooms.contains(&"101".to_string()));
    }

    #[test]
    fn expands_unresolved_absences_and_handles_partial_group_actions() {
        let mut teachers_map: BTreeMap<String, HashMap<String, Vec<TeacherBaseLesson>>> =
            BTreeMap::new();
        let mut bakeeva_days = HashMap::new();
        bakeeva_days.insert(
            "Пятница".to_string(),
            vec![
                TeacherBaseLesson {
                    num: 4,
                    class_name: "9а".to_string(),
                    room: "210".to_string(),
                },
                TeacherBaseLesson {
                    num: 5,
                    class_name: "9а".to_string(),
                    room: "210".to_string(),
                },
            ],
        );
        teachers_map.insert("Бакеева Т.".to_string(), bakeeva_days);

        let subs = SubstitutionsResponse {
            substitutions: vec![
                // Lesson 5 already has an explicit partial-dismissal window substitution
                Substitution {
                    date: "2026-12-11".to_string(),
                    lesson: 5,
                    class_names: vec!["9а".to_string()],
                    absent_teacher: "Бакеева Т.".to_string(),
                    replacement_type: "window".to_string(),
                    partial_dismissal: Some(true),
                    reason: "Подгруппа отпущена".to_string(),
                    ..Default::default()
                },
                // Lesson 1 has partial arrival (one subgroup comes later, other studies)
                Substitution {
                    date: "2026-12-11".to_string(),
                    lesson: 1,
                    class_names: vec!["9а".to_string()],
                    absent_teacher: "Иванов И.".to_string(),
                    replacement_type: "late".to_string(),
                    partial_arrival: Some(true),
                    arrival_lesson: Some(2),
                    ..Default::default()
                },
            ],
            absences: vec![crate::models::TeacherAbsence {
                id: "abs-1".to_string(),
                absent_teacher: "Бакеева Т.".to_string(),
                date_from: "2026-12-11".to_string(),
                date_to: "2026-12-11".to_string(),
                absence_reason: "Пробный ЕГЭ".to_string(),
                lesson_slots: Some(vec![
                    crate::models::AbsenceLessonSlot {
                        date: "2026-12-11".to_string(),
                        lesson: 4,
                    },
                    crate::models::AbsenceLessonSlot {
                        date: "2026-12-11".to_string(),
                        lesson: 5,
                    },
                ]),
            }],
        };

        let expanded =
            expand_substitutions_with_absences("2026-12-11", "Пятница", &subs, &teachers_map);
        let base = vec![
            BaseLesson {
                num: 1,
                subject: "Англ.язык".to_string(),
                room: "218".to_string(),
            },
            BaseLesson {
                num: 4,
                subject: "Химия".to_string(),
                room: "210".to_string(),
            },
            BaseLesson {
                num: 5,
                subject: "Биология".to_string(),
                room: "210".to_string(),
            },
        ];

        let merged = merge_schedule(
            "9а",
            "2026-12-11",
            "Пятница",
            base,
            LiveScheduleData {
                substitutions: &expanded,
                releases: &ClassReleasesResponse::default(),
                bells: &BellScheduleResponse::default(),
                reservations: &RoomReservationsResponse::default(),
            },
        );

        let l1 = merged.lessons.iter().find(|l| l.num == 1).unwrap();
        assert!(l1.replaced);
        assert!(!l1.cancelled);

        let l4 = merged.lessons.iter().find(|l| l.num == 4).unwrap();
        assert!(l4.replaced);
        assert_eq!(l4.note.as_deref(), Some("Требуется замена · Пробный ЕГЭ"));

        let l5 = merged.lessons.iter().find(|l| l.num == 5).unwrap();
        assert!(l5.replaced);
        assert_eq!(l5.subject, "Биология"); // partial_dismissal does not wipe subject to "Окно"
        assert_eq!(l5.note.as_deref(), Some("Подгруппа отпущена"));
    }
}
