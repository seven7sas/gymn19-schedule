use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Datelike, Duration, NaiveDate, Weekday};

use crate::models::{
    BaseLesson, BellScheduleResponse, ClassReleasesResponse, FreeRoomsByLesson, FreeRoomsResponse,
    LessonGroupItem, LessonItem, RoomReservationsResponse, RoomSlot, ScheduleResponse,
    Substitution, SubstitutionsResponse, TeacherBaseLesson, TeacherLessonItem,
    TeacherScheduleResponse,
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
    merge_schedule_with_teachers(class_name, date_str, day_name, base_lessons, live, None)
}

fn subject_code(value: &str) -> String {
    value
        .to_lowercase()
        .replace('ё', "е")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn is_placeholder_value(value: &str) -> bool {
    let lower = value.trim().to_lowercase();
    matches!(lower.as_str(), "" | "-" | "—" | "–" | "нет")
}

fn clean_meaningful(value: &str) -> Option<String> {
    if is_placeholder_value(value) {
        None
    } else {
        Some(value.trim().to_string())
    }
}

fn conceptual_subjects(raw_subject: &str) -> Vec<String> {
    let parts: Vec<&str> = raw_subject
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < parts.len() {
        let cur = parts[i];
        let next = parts.get(i + 1).copied().unwrap_or("");
        let cur_code = subject_code(cur);
        let next_code = subject_code(next);
        if cur_code.contains("родняз")
            && (next_code.contains("гося") || next_code.contains("государственныйязык"))
        {
            out.push(format!("{} / {}", cur, next));
            i += 2;
        } else {
            out.push(cur.to_string());
            i += 1;
        }
    }
    out
}

fn late_arrival_label(arrival: u8) -> String {
    let form = match arrival {
        2 => Some("ко второму"),
        3 => Some("к третьему"),
        4 => Some("к четвёртому"),
        5 => Some("к пятому"),
        6 => Some("к шестому"),
        7 => Some("к седьмому"),
        8 => Some("к восьмому"),
        9 => Some("к девятому"),
        10 => Some("к десятому"),
        11 => Some("к одиннадцатому"),
        12 => Some("к двенадцатому"),
        13 => Some("к тринадцатому"),
        14 => Some("к четырнадцатому"),
        _ => None,
    };
    match form {
        Some(f) => format!("Приходят {} уроку", f),
        None => format!("Приходят к {}-му уроку", arrival),
    }
}

fn push_unique_str(list: &mut Vec<String>, val: &str) {
    let trimmed = val.trim();
    if !trimmed.is_empty() && !list.iter().any(|existing| existing == trimmed) {
        list.push(trimmed.to_string());
    }
}

fn append_lesson_note(existing: &mut Option<String>, addition: &str) {
    let trimmed = addition.trim();
    if trimmed.is_empty() {
        return;
    }
    match existing {
        None => *existing = Some(trimmed.to_string()),
        Some(cur) => {
            if !cur.split(" · ").any(|p| p.trim() == trimmed) {
                cur.push_str(" · ");
                cur.push_str(trimmed);
            }
        }
    }
}

fn build_initial_groups(
    lesson_num: u8,
    base_subject: &str,
    base_room: &str,
    day_name: &str,
    target_class_key: &str,
    teachers_map: Option<&BTreeMap<String, HashMap<String, Vec<TeacherBaseLesson>>>>,
) -> Vec<LessonGroupItem> {
    let subjects = conceptual_subjects(base_subject);
    let rooms: Vec<String> = base_room
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect();

    if let Some(tmap) = teachers_map {
        let mut raw_assignments: Vec<(String, String)> = Vec::new();
        for (teacher, day_lessons_map) in tmap {
            let Some(slots) = day_lessons_map.get(day_name) else {
                continue;
            };
            for slot in slots {
                if slot.num != lesson_num {
                    continue;
                }
                let matches_class = slot
                    .class_name
                    .split(['/', ',', ';'])
                    .any(|c| normalize_class_key(c) == target_class_key);
                if matches_class {
                    if let Some(existing) = raw_assignments.iter_mut().find(|(t, _)| t == teacher) {
                        if existing.1.is_empty() && !slot.room.trim().is_empty() {
                            existing.1 = slot.room.trim().to_string();
                        }
                    } else {
                        raw_assignments.push((teacher.clone(), slot.room.trim().to_string()));
                    }
                }
            }
        }

        if !raw_assignments.is_empty() {
            if rooms.len() > 1 {
                raw_assignments.sort_by_key(|(_, t_room)| {
                    let code = subject_code(t_room);
                    if code.is_empty() {
                        usize::MAX
                    } else {
                        rooms
                            .iter()
                            .position(|r| subject_code(r) == code)
                            .unwrap_or(usize::MAX)
                    }
                });
            }
            let mut groups = Vec::with_capacity(raw_assignments.len());
            for (idx, (teacher, t_room)) in raw_assignments.into_iter().enumerate() {
                let t_room_code = subject_code(&t_room);
                let matched_subject = if subjects.len() == rooms.len() && !t_room_code.is_empty() {
                    subjects
                        .iter()
                        .zip(rooms.iter())
                        .find(|(_, r)| subject_code(r) == t_room_code)
                        .map(|(s, _)| s.clone())
                } else {
                    None
                };

                let subject = matched_subject
                    .or_else(|| {
                        if subjects.len() == 1 {
                            Some(subjects[0].clone())
                        } else {
                            subjects.get(idx).cloned()
                        }
                    })
                    .unwrap_or_else(|| base_subject.trim().to_string());

                let room = if !t_room.is_empty() {
                    t_room
                } else if rooms.len() == 1 {
                    rooms[0].clone()
                } else {
                    rooms.get(idx).cloned().unwrap_or_default()
                };

                groups.push(LessonGroupItem {
                    subject,
                    teacher,
                    room,
                    replaced: false,
                    cancelled: false,
                    status: None,
                });
            }
            return groups;
        }
    }

    if subjects.len() > 1 && subjects.len() == rooms.len() {
        return subjects
            .into_iter()
            .zip(rooms)
            .map(|(subject, room)| LessonGroupItem {
                subject,
                teacher: String::new(),
                room,
                replaced: false,
                cancelled: false,
                status: None,
            })
            .collect();
    }

    Vec::new()
}

fn recompute_lesson_summary_from_groups(lesson: &mut LessonItem) {
    if lesson.groups.is_empty() {
        return;
    }

    if lesson.groups.len() == 1 {
        let g = &lesson.groups[0];
        let cleaned_subj = lesson.subject.trim().trim_matches('/').trim();
        if !cleaned_subj.is_empty() && lesson.subject != "Окно" {
            lesson.subject = cleaned_subj.to_string();
        }
        if !g.teacher.trim().is_empty() {
            lesson.teacher = Some(g.teacher.trim().to_string());
        }
        if !g.room.trim().is_empty() && lesson.room.trim().is_empty() && !lesson.cancelled {
            lesson.room = g.room.trim().to_string();
        }
        lesson.groups.clear();
        return;
    }

    // 2+ subgroups: derive active summary for compact widget views while preserving full `groups` for app cards
    lesson.teacher = None;
    let active: Vec<&LessonGroupItem> = lesson.groups.iter().filter(|g| !g.cancelled).collect();
    if !active.is_empty() {
        let mut subjects = Vec::new();
        let mut rooms = Vec::new();
        for g in &active {
            push_unique_str(&mut subjects, &g.subject);
            push_unique_str(&mut rooms, &g.room);
        }
        if !subjects.is_empty() {
            lesson.subject = subjects.join(" / ");
        }
        lesson.room = rooms.join(" / ");
        lesson.cancelled = false;
    } else {
        let all_windows = lesson.groups.iter().all(|g| {
            g.status
                .as_deref()
                .is_some_and(|st| st.to_lowercase().starts_with("окно"))
        });
        if all_windows {
            lesson.subject = "Окно".to_string();
            lesson.room.clear();
            lesson.cancelled = false;
        } else {
            let mut subjects = Vec::new();
            for g in &lesson.groups {
                push_unique_str(&mut subjects, &g.subject);
            }
            if !subjects.is_empty() {
                lesson.subject = subjects.join(" / ");
            }
            lesson.cancelled = true;
        }
    }
}

/// Enriched class schedule merge mirroring `rasp.gymn19.ru/app.js` subgroup & teacher assignment rules.
pub fn merge_schedule_with_teachers(
    class_name: &str,
    date_str: &str,
    day_name: &str,
    base_lessons: Vec<BaseLesson>,
    live: LiveScheduleData<'_>,
    teachers_map: Option<&BTreeMap<String, HashMap<String, Vec<TeacherBaseLesson>>>>,
) -> ScheduleResponse {
    let substitutions = live.substitutions;
    let releases = live.releases;
    let bells = live.bells;
    let reservations = live.reservations;
    let target_key = normalize_class_key(class_name);

    let mut lessons: Vec<LessonItem> = base_lessons
        .into_iter()
        .map(|b| {
            let groups = build_initial_groups(
                b.num,
                &b.subject,
                &b.room,
                day_name,
                &target_key,
                teachers_map,
            );
            let mut room = b.room;
            if groups.len() > 1 {
                let mut all_rooms = Vec::new();
                for g in &groups {
                    push_unique_str(&mut all_rooms, &g.room);
                }
                if all_rooms.len() > room.split('/').filter(|s| !s.trim().is_empty()).count() {
                    room = all_rooms.join(" / ");
                }
            }
            LessonItem {
                num: b.num,
                subject: b.subject,
                room,
                time: String::new(),
                replaced: false,
                cancelled: false,
                note: None,
                teacher: None,
                groups,
            }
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
            for g in &mut lesson.groups {
                g.cancelled = true;
                g.replaced = true;
            }
            recompute_lesson_summary_from_groups(lesson);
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

    // 1. Handle lesson number swaps / moves (effective_lesson != lesson)
    for sub in &matching_subs {
        let eff = sub.effective_lesson();
        if eff != sub.lesson && eff > 0 {
            let src_idx = lessons.iter().position(|l| l.num == sub.lesson);
            let dst_idx = lessons.iter().position(|l| l.num == eff);
            match (src_idx, dst_idx) {
                (Some(si), Some(di)) => {
                    let src_subj = lessons[si].subject.clone();
                    let src_room = lessons[si].room.clone();
                    let src_groups = lessons[si].groups.clone();
                    lessons[si].subject = lessons[di].subject.clone();
                    lessons[si].room = lessons[di].room.clone();
                    lessons[si].groups = lessons[di].groups.clone();
                    lessons[di].subject = src_subj;
                    lessons[di].room = src_room;
                    lessons[di].groups = src_groups;
                    lessons[si].replaced = true;
                    lessons[di].replaced = true;
                }
                (Some(si), None) => {
                    let src_subj = std::mem::take(&mut lessons[si].subject);
                    let src_room = std::mem::take(&mut lessons[si].room);
                    let src_groups = std::mem::take(&mut lessons[si].groups);
                    lessons[si].replaced = false;
                    lessons.push(LessonItem {
                        num: eff,
                        subject: src_subj,
                        room: src_room,
                        time: String::new(),
                        replaced: true,
                        cancelled: false,
                        note: None,
                        teacher: None,
                        groups: src_groups,
                    });
                }
                _ => {}
            }
        }
    }

    // 2. Handle group-move (moving subgroup lessons from `from_lesson` to `sub.lesson`)
    for sub in &matching_subs {
        if !sub.is_group_move() {
            continue;
        }
        let target_num = sub.effective_lesson();
        if target_num == 0 {
            continue;
        }

        // Remove moved subgroups from their source `from_lesson` slots
        for mv in &sub.group_moves {
            let Some(from_num) = mv.from_lesson else {
                continue;
            };
            let src_teacher_key = normalize_text_key(mv.effective_source_teacher());
            if let Some(src_lesson) = lessons.iter_mut().find(|l| l.num == from_num) {
                if !src_lesson.groups.is_empty() && !src_teacher_key.is_empty() {
                    let mut removed_any = false;
                    for g in &mut src_lesson.groups {
                        if normalize_text_key(&g.teacher) == src_teacher_key {
                            g.cancelled = true;
                            g.replaced = true;
                            g.status = Some(format!("Перенесено на {}-й ур.", target_num));
                            removed_any = true;
                        }
                    }
                    if removed_any {
                        src_lesson.replaced = true;
                        append_lesson_note(
                            &mut src_lesson.note,
                            &format!("Подгруппа перенесена на {}-й урок", target_num),
                        );
                    }
                } else if src_lesson.groups.is_empty() {
                    src_lesson.cancelled = true;
                    src_lesson.replaced = true;
                    append_lesson_note(
                        &mut src_lesson.note,
                        &format!("Перенесено на {}-й урок", target_num),
                    );
                }
            }
        }

        let item = find_or_insert_lesson(&mut lessons, target_num);
        let moved_groups: Vec<LessonGroupItem> = sub
            .group_moves
            .iter()
            .filter(|m| !m.subject.trim().is_empty() || !m.room.trim().is_empty())
            .map(|m| LessonGroupItem {
                subject: m.subject.trim().to_string(),
                teacher: m.teacher.trim().to_string(),
                room: m.room.trim().to_string(),
                replaced: true,
                cancelled: false,
                status: m.from_lesson.map(|fl| format!("С {}-го урока", fl)),
            })
            .collect();

        if !moved_groups.is_empty() {
            let mut subjects = Vec::new();
            let mut rooms = Vec::new();
            for g in &moved_groups {
                push_unique_str(&mut subjects, &g.subject);
                push_unique_str(&mut rooms, &g.room);
            }
            item.subject = subjects.join(" / ");
            item.room = rooms.join(" / ");
            item.groups = moved_groups;
        }
        item.replaced = true;
        append_lesson_note(&mut item.note, "Уроки подгрупп перенесены");
    }

    // 3. Handle regular and subgroup substitutions
    for sub in &matching_subs {
        if sub.is_group_move() {
            continue;
        }
        let target_num = sub.effective_lesson();
        if target_num == 0 {
            continue;
        }

        let item = find_or_insert_lesson(&mut lessons, target_num);
        let absent_key = normalize_text_key(&sub.absent_teacher);
        let has_multi_groups = item.groups.len() > 1;
        let whole_class_forced = sub.merge_whole_class == Some(true);

        // Normalize custom-teacher admin entries like replacementTeacher="уходят домой" or "окно"
        let repl_teacher_lower = sub.replacement_teacher.trim().to_lowercase();
        let effective_type = match sub.replacement_type.as_str() {
            "teacher" | "" if repl_teacher_lower == "уходят домой" => "home",
            "teacher" | "" if repl_teacher_lower == "окно" => "window",
            other => other,
        };

        match effective_type {
            "late" => {
                let arrival = sub.arrival_lesson.unwrap_or(sub.lesson.saturating_add(1));
                let is_partial = sub.partial_arrival == Some(true)
                    || (has_multi_groups && !whole_class_forced && !absent_key.is_empty());
                item.replaced = true;

                if is_partial
                    && has_multi_groups
                    && let Some(g) = item
                        .groups
                        .iter_mut()
                        .find(|g| normalize_text_key(&g.teacher) == absent_key)
                {
                    g.cancelled = arrival > target_num;
                    g.replaced = true;
                    g.status = Some(late_arrival_label(arrival));
                    let note = non_empty(&sub.reason).unwrap_or_else(|| {
                        format!(
                            "Группа {} — {}; остальные учатся",
                            sub.absent_teacher.trim(),
                            late_arrival_label(arrival).to_lowercase()
                        )
                    });
                    append_lesson_note(&mut item.note, &note);
                } else {
                    if !is_partial && arrival > target_num {
                        item.cancelled = true;
                        for g in &mut item.groups {
                            g.cancelled = true;
                            g.replaced = true;
                        }
                    }
                    let note = non_empty(&sub.reason)
                        .or_else(|| clean_meaningful(&sub.replacement_teacher))
                        .unwrap_or_else(|| {
                            if is_partial && !sub.absent_teacher.trim().is_empty() {
                                format!(
                                    "Группа {} приходит к {}-му уроку",
                                    sub.absent_teacher.trim(),
                                    arrival
                                )
                            } else {
                                late_arrival_label(arrival)
                            }
                        });
                    append_lesson_note(&mut item.note, &note);
                }
            }
            "window" => {
                item.replaced = true;
                let is_partial = sub.partial_dismissal == Some(true)
                    || (has_multi_groups && !whole_class_forced && !absent_key.is_empty());

                if is_partial
                    && has_multi_groups
                    && let Some(g) = item
                        .groups
                        .iter_mut()
                        .find(|g| normalize_text_key(&g.teacher) == absent_key)
                {
                    let status_text = match non_empty(&sub.reason) {
                        Some(r) => format!("Окно · {}", r),
                        None => "Окно".to_string(),
                    };
                    g.cancelled = true;
                    g.replaced = true;
                    g.room.clear();
                    g.status = Some(status_text);
                    let note = match non_empty(&sub.reason) {
                        Some(r) => {
                            format!("Группа {} — окно · {}", sub.absent_teacher.trim(), r)
                        }
                        None => format!("Группа {} — окно", sub.absent_teacher.trim()),
                    };
                    append_lesson_note(&mut item.note, &note);
                } else if sub.partial_dismissal == Some(true) {
                    let note =
                        non_empty(&sub.reason).unwrap_or_else(|| "Подгруппа отпущена".to_string());
                    append_lesson_note(&mut item.note, &note);
                } else {
                    item.subject = "Окно".to_string();
                    item.room.clear();
                    for g in &mut item.groups {
                        g.cancelled = true;
                        g.replaced = true;
                        g.room.clear();
                        g.status = Some("Окно".to_string());
                    }
                    if let Some(r) = non_empty(&sub.reason) {
                        append_lesson_note(&mut item.note, &r);
                    }
                }
            }
            "home" => {
                item.replaced = true;
                let is_subgroup_only =
                    has_multi_groups && !whole_class_forced && !absent_key.is_empty();
                if is_subgroup_only
                    && let Some(g) = item
                        .groups
                        .iter_mut()
                        .find(|g| normalize_text_key(&g.teacher) == absent_key)
                {
                    g.cancelled = true;
                    g.replaced = true;
                    g.room.clear();
                    g.status = Some("Уходят домой".to_string());
                    let note = match non_empty(&sub.reason) {
                        Some(r) => format!(
                            "Группа {} — уходят домой · {}",
                            sub.absent_teacher.trim(),
                            r
                        ),
                        None => format!("Группа {} — уходят домой", sub.absent_teacher.trim()),
                    };
                    append_lesson_note(&mut item.note, &note);
                } else {
                    item.cancelled = true;
                    for g in &mut item.groups {
                        g.cancelled = true;
                        g.replaced = true;
                    }
                    let note = non_empty(&sub.reason).unwrap_or_else(|| "Уходят домой".to_string());
                    append_lesson_note(&mut item.note, &note);
                }
            }
            "unresolved" => {
                item.replaced = true;
                if has_multi_groups
                    && !whole_class_forced
                    && !absent_key.is_empty()
                    && let Some(g) = item
                        .groups
                        .iter_mut()
                        .find(|g| normalize_text_key(&g.teacher) == absent_key)
                {
                    g.replaced = true;
                    g.status = Some("Требуется замена".to_string());
                    let note = format!("Требуется замена для группы {}", sub.absent_teacher.trim());
                    append_lesson_note(&mut item.note, &note);
                } else {
                    let note = match non_empty(&sub.reason) {
                        Some(r) if r.to_lowercase().contains("замен") => r,
                        Some(r) => format!("Требуется замена · {}", r),
                        None => "Требуется замена".to_string(),
                    };
                    append_lesson_note(&mut item.note, &note);
                }
            }
            "teacher" | "" => {
                item.replaced = true;
                let clean_subj = clean_meaningful(&sub.replacement_subject);
                let clean_teacher = clean_meaningful(&sub.replacement_teacher);
                let clean_room = clean_meaningful(&sub.room);

                // Check room-duty event where teacher conducts event with their own class
                let duty_event_title = if sub.source == "room-reservation"
                    && !absent_key.is_empty()
                    && normalize_text_key(&sub.replacement_teacher) == absent_key
                {
                    reservations
                        .reservations
                        .iter()
                        .find(|r| r.id == sub.reservation_id)
                        .and_then(|r| non_empty(&r.title))
                } else {
                    None
                };

                if let Some(title) = duty_event_title {
                    if let Some(subj) = clean_subj {
                        item.subject = subj;
                    }
                    if let Some(room) = clean_room {
                        item.room = room;
                    }
                    item.groups.clear();
                    append_lesson_note(&mut item.note, &format!("{}: занятие с классом", title));
                } else if has_multi_groups
                    && !whole_class_forced
                    && !absent_key.is_empty()
                    && let Some(g) = item
                        .groups
                        .iter_mut()
                        .find(|g| normalize_text_key(&g.teacher) == absent_key)
                {
                    if let Some(ref subj) = clean_subj {
                        g.subject = subj.clone();
                    }
                    if let Some(ref t) = clean_teacher {
                        g.teacher = t.clone();
                    }
                    if let Some(ref r) = clean_room {
                        g.room = r.clone();
                    }
                    g.replaced = true;
                    g.status = Some(format!("Вместо {}", sub.absent_teacher.trim()));

                    let details = [clean_subj.as_deref(), clean_teacher.as_deref()]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let note = if details.is_empty() {
                        format!("Замена ({})", sub.absent_teacher.trim())
                    } else {
                        format!("Замена ({}): {}", sub.absent_teacher.trim(), details)
                    };
                    append_lesson_note(&mut item.note, &note);
                } else {
                    if whole_class_forced {
                        item.groups.clear();
                    }
                    if let Some(subj) = clean_subj {
                        item.subject = subj;
                    }
                    if let Some(room) = clean_room {
                        item.room = room;
                    }
                    if let Some(t) = clean_teacher {
                        if item.groups.len() == 1 {
                            item.groups[0].teacher = t.clone();
                            item.groups[0].replaced = true;
                        }
                        append_lesson_note(&mut item.note, &format!("Замена: {}", t));
                    } else if let Some(r) = non_empty(&sub.reason) {
                        append_lesson_note(&mut item.note, &r);
                    }
                }
            }
            _ => {
                item.replaced = true;
                if let Some(note) =
                    non_empty(&sub.reason).or_else(|| clean_meaningful(&sub.replacement_teacher))
                {
                    append_lesson_note(&mut item.note, &note);
                }
            }
        }
    }

    // 4. Subgroup-aware room reservation moves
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

            let Some(to_room) = mv.to_room.as_deref().and_then(non_empty) else {
                continue;
            };
            let Some(item) = lessons.iter_mut().find(|l| l.num == lesson_num) else {
                continue;
            };

            let move_teacher_keys: Vec<String> = mv
                .teachers
                .as_ref()
                .map(|ts| ts.iter().map(|t| normalize_text_key(t)).collect())
                .unwrap_or_default();
            let from_room_code = mv
                .from_room
                .as_deref()
                .map(subject_code)
                .unwrap_or_default();

            let mut updated_group = false;
            if !item.groups.is_empty() {
                for g in &mut item.groups {
                    let teacher_matches = !move_teacher_keys.is_empty()
                        && move_teacher_keys.contains(&normalize_text_key(&g.teacher));
                    let room_matches = move_teacher_keys.is_empty()
                        && !from_room_code.is_empty()
                        && subject_code(&g.room) == from_room_code;
                    if teacher_matches || room_matches {
                        g.room = to_room.clone();
                        g.replaced = true;
                        updated_group = true;
                    }
                }
            }

            if !updated_group {
                if !from_room_code.is_empty() && item.room.contains('/') {
                    let parts: Vec<String> = item
                        .room
                        .split('/')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|r| {
                            if subject_code(r) == from_room_code {
                                to_room.clone()
                            } else {
                                r.to_string()
                            }
                        })
                        .collect();
                    item.room = parts.join(" / ");
                } else {
                    item.room = to_room;
                }
            }

            item.replaced = true;
            let note = if res.title.trim().is_empty() {
                "Перенос кабинета".to_string()
            } else {
                format!("Перенос кабинета ({})", res.title.trim())
            };
            if item.note.is_none() {
                append_lesson_note(&mut item.note, &note);
            }
        }
    }

    // 5. Partial class releases mark specific lessons as cancelled instead of deleting them
    for rel in &matching_releases {
        if let Some(ref nums) = rel.lessons {
            let reason_text = rel
                .reason
                .as_deref()
                .and_then(non_empty)
                .unwrap_or_else(|| "Урок отменён".to_string());
            for lesson in &mut lessons {
                if nums.contains(&lesson.num) {
                    for g in &mut lesson.groups {
                        g.cancelled = true;
                        g.replaced = true;
                    }
                    lesson.cancelled = true;
                    lesson.replaced = true;
                    lesson.note = Some(reason_text.clone());
                }
            }
        }
    }

    // 6. Finalize group summaries, filter empty slots, sort, and assign bell times
    for lesson in &mut lessons {
        if !lesson.cancelled {
            recompute_lesson_summary_from_groups(lesson);
        } else if lesson.groups.len() == 1 {
            if !lesson.groups[0].teacher.trim().is_empty() {
                lesson.teacher = Some(lesson.groups[0].teacher.trim().to_string());
            }
            lesson.groups.clear();
        }
    }

    lessons.retain(|l| {
        l.replaced
            || l.cancelled
            || !l.subject.is_empty()
            || !l.room.is_empty()
            || l.note.is_some()
            || !l.groups.is_empty()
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
        teacher: None,
        groups: Vec::new(),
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
        assert!(
            l5.note
                .as_deref()
                .unwrap_or("")
                .contains("Подгруппа отпущена")
        );
    }

    #[test]
    fn handles_subgroup_window_custom_home_group_move_and_room_moves() {
        let mut teachers_map: BTreeMap<String, HashMap<String, Vec<TeacherBaseLesson>>> =
            BTreeMap::new();

        let mut sharafutdinova = HashMap::new();
        sharafutdinova.insert(
            "Пятница".to_string(),
            vec![
                TeacherBaseLesson {
                    num: 2,
                    class_name: "9а".to_string(),
                    room: "218".to_string(),
                },
                TeacherBaseLesson {
                    num: 3,
                    class_name: "9а".to_string(),
                    room: "218".to_string(),
                },
            ],
        );
        teachers_map.insert("Шарафутдинова А.".to_string(), sharafutdinova);

        let mut shakirzyanova = HashMap::new();
        shakirzyanova.insert(
            "Пятница".to_string(),
            vec![
                TeacherBaseLesson {
                    num: 2,
                    class_name: "9а".to_string(),
                    room: "214".to_string(),
                },
                TeacherBaseLesson {
                    num: 3,
                    class_name: "9а".to_string(),
                    room: "214".to_string(),
                },
                TeacherBaseLesson {
                    num: 5,
                    class_name: "9а".to_string(),
                    room: "214".to_string(),
                },
            ],
        );
        teachers_map.insert("Шакирзянова Г.".to_string(), shakirzyanova);

        let mut fizruk = HashMap::new();
        fizruk.insert(
            "Пятница".to_string(),
            vec![TeacherBaseLesson {
                num: 6,
                class_name: "9а".to_string(),
                room: "Спорт.зал2".to_string(),
            }],
        );
        teachers_map.insert("Халиуллин Э.".to_string(), fizruk);

        let base = vec![
            // Lesson 2: two English subgroups (218 + 214), only Shakirzyanova has window
            BaseLesson {
                num: 2,
                subject: "Англ.язык /".to_string(),
                room: "218 / 214".to_string(),
            },
            // Lesson 3: two English subgroups; Shakirzyanova moved via group-move to lesson 4,
            // and Sharafutdinova moved via room-reservations to room 301
            BaseLesson {
                num: 3,
                subject: "Англ.язык /".to_string(),
                room: "218 / 214".to_string(),
            },
            // Lesson 5: only Shakirzyanova teaches English -> whole lesson becomes "Окно"
            BaseLesson {
                num: 5,
                subject: "Англ.язык /".to_string(),
                room: "214".to_string(),
            },
            // Lesson 6: customTeacher "уходят домой" with placeholder replacementSubject "-"
            BaseLesson {
                num: 6,
                subject: "Физ-ра".to_string(),
                room: "Спорт.зал2".to_string(),
            },
        ];

        let subs = SubstitutionsResponse {
            substitutions: vec![
                Substitution {
                    date: "2026-12-11".to_string(),
                    lesson: 2,
                    class_names: vec!["9а".to_string()],
                    absent_teacher: "Шакирзянова Г.".to_string(),
                    replacement_type: "window".to_string(),
                    reason: "Пробный ЕГЭ".to_string(),
                    ..Default::default()
                },
                Substitution {
                    date: "2026-12-11".to_string(),
                    lesson: 4,
                    class_names: vec!["9а".to_string()],
                    replacement_type: "group-move".to_string(),
                    group_moves: vec![crate::models::GroupMove {
                        class_names: vec!["9а".to_string()],
                        subject: "Англ.язык".to_string(),
                        teacher: "Шакирзянова Г.".to_string(),
                        source_teacher: "Шакирзянова Г.".to_string(),
                        from_lesson: Some(3),
                        from_room: "214".to_string(),
                        room: "215".to_string(),
                    }],
                    ..Default::default()
                },
                Substitution {
                    date: "2026-12-11".to_string(),
                    lesson: 5,
                    class_names: vec!["9а".to_string()],
                    absent_teacher: "Шакирзянова Г.".to_string(),
                    replacement_type: "window".to_string(),
                    reason: "Пробный ЕГЭ".to_string(),
                    ..Default::default()
                },
                Substitution {
                    date: "2026-12-11".to_string(),
                    lesson: 6,
                    class_names: vec!["9а".to_string()],
                    absent_teacher: "Халиуллин Э.".to_string(),
                    replacement_type: "teacher".to_string(),
                    replacement_teacher: "уходят домой".to_string(),
                    replacement_subject: "-".to_string(),
                    room: "110".to_string(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let reservations = RoomReservationsResponse {
            reservations: vec![crate::models::RoomReservation {
                date: "2026-12-11".to_string(),
                room: "218".to_string(),
                moves: vec![crate::models::RoomMove {
                    lesson: Some(3),
                    class_names: Some(vec!["9а".to_string()]),
                    from_room: Some("218".to_string()),
                    to_room: Some("301".to_string()),
                    teachers: Some(vec!["Шарафутдинова А.".to_string()]),
                    ..Default::default()
                }],
                ..Default::default()
            }],
        };

        let merged = merge_schedule_with_teachers(
            "9а",
            "2026-12-11",
            "Пятница",
            base,
            LiveScheduleData {
                substitutions: &subs,
                releases: &ClassReleasesResponse::default(),
                bells: &BellScheduleResponse::default(),
                reservations: &reservations,
            },
            Some(&teachers_map),
        );

        // Lesson 2: Sharafutdinova still teaches in 218, Shakirzyanova has window!
        let l2 = merged.lessons.iter().find(|l| l.num == 2).unwrap();
        assert_eq!(l2.subject, "Англ.язык");
        assert_eq!(l2.room, "218");
        assert!(!l2.cancelled);
        assert!(l2.replaced);
        assert_eq!(l2.groups.len(), 2);
        assert!(!l2.groups[0].cancelled);
        assert!(l2.groups[1].cancelled);

        // Lesson 3: Sharafutdinova moved to 301, Shakirzyanova moved to lesson 4
        let l3 = merged.lessons.iter().find(|l| l.num == 3).unwrap();
        assert_eq!(l3.subject, "Англ.язык");
        assert_eq!(l3.room, "301");
        assert!(!l3.cancelled);

        // Lesson 4: created via group-move in room 215
        let l4 = merged.lessons.iter().find(|l| l.num == 4).unwrap();
        assert_eq!(l4.subject, "Англ.язык");
        assert_eq!(l4.room, "215");
        assert_eq!(l4.teacher.as_deref(), Some("Шакирзянова Г."));

        // Lesson 5: single subgroup -> whole lesson becomes "Окно"
        let l5 = merged.lessons.iter().find(|l| l.num == 5).unwrap();
        assert_eq!(l5.subject, "Окно");
        assert_eq!(l5.room, "");

        // Lesson 6: customTeacher "уходят домой" + subject "-" -> cancelled, subject NOT "-"
        let l6 = merged.lessons.iter().find(|l| l.num == 6).unwrap();
        assert!(l6.cancelled);
        assert_eq!(l6.subject, "Физ-ра");
    }
}
