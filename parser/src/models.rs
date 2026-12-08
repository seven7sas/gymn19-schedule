use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleResponse {
    pub class_name: String,
    pub date: String,
    pub day_name: String,
    pub release_reason: Option<String>,
    pub lessons: Vec<LessonItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LessonGroupItem {
    pub subject: String,
    pub teacher: String,
    pub room: String,
    #[serde(default)]
    pub replaced: bool,
    #[serde(default)]
    pub cancelled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LessonItem {
    pub num: u8,
    pub subject: String,
    pub room: String,
    pub time: String,
    pub replaced: bool,
    #[serde(default)]
    pub cancelled: bool,
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub teacher: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<LessonGroupItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeacherScheduleResponse {
    pub teacher_name: String,
    pub date: String,
    pub day_name: String,
    pub lessons: Vec<TeacherLessonItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TeacherLessonItem {
    pub num: u8,
    pub time: String,
    pub class_name: String,
    pub subject: String,
    pub room: String,
    pub replaced: bool,
    pub cancelled: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FreeRoomsResponse {
    pub date: String,
    pub day_name: String,
    pub total_rooms: usize,
    pub by_lesson: Vec<FreeRoomsByLesson>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FreeRoomsByLesson {
    pub num: u8,
    pub time: String,
    pub free_rooms: Vec<String>,
    pub busy_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ErrorResponse {
    pub error: String,
}

#[derive(Debug, Clone)]
pub struct BaseLesson {
    pub num: u8,
    pub subject: String,
    pub room: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeacherBaseLesson {
    pub num: u8,
    pub class_name: String,
    pub room: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomSlot {
    pub num: u8,
    pub class_names: Vec<String>,
    pub teacher: String,
    pub subject: String,
    pub raw_occupied: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct AbsenceLessonSlot {
    pub date: String,
    pub lesson: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct TeacherAbsence {
    pub id: String,
    pub absent_teacher: String,
    pub date_from: String,
    pub date_to: String,
    pub absence_reason: String,
    pub lesson_slots: Option<Vec<AbsenceLessonSlot>>,
}

impl TeacherAbsence {
    pub fn covers_slot(&self, date: &str, lesson: u8) -> bool {
        if self.date_from.as_str() > date || self.date_to.as_str() < date {
            return false;
        }
        match &self.lesson_slots {
            None => true,
            Some(slots) => slots.iter().any(|s| s.date == date && s.lesson == lesson),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SubstitutionsResponse {
    pub substitutions: Vec<Substitution>,
    pub absences: Vec<TeacherAbsence>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct GroupMove {
    pub subject: String,
    pub teacher: String,
    pub source_teacher: String,
    pub from_lesson: Option<u8>,
    pub from_room: String,
    pub room: String,
    pub class_names: Vec<String>,
}

impl GroupMove {
    pub fn effective_source_teacher(&self) -> &str {
        let st = self.source_teacher.trim();
        if st.is_empty() {
            self.teacher.trim()
        } else {
            st
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Substitution {
    pub date: String,
    pub day: String,
    pub lesson: u8,
    pub replacement_lesson: Option<u8>,
    pub class_names: Vec<String>,
    pub class_name: Option<String>,
    pub subject: String,
    pub room: String,
    pub absent_teacher: String,
    pub replacement: String,
    pub replacement_teacher: String,
    pub replacement_type: String,
    pub replacement_subject: String,
    pub reason: String,
    pub arrival_lesson: Option<u8>,
    pub partial_arrival: Option<bool>,
    pub partial_dismissal: Option<bool>,
    pub merge_whole_class: Option<bool>,
    pub reservation_id: String,
    pub source: String,
    pub group_moves: Vec<GroupMove>,
}

impl Substitution {
    pub fn effective_lesson(&self) -> u8 {
        self.replacement_lesson
            .filter(|&n| n > 0)
            .unwrap_or(self.lesson)
    }

    pub fn is_group_move(&self) -> bool {
        self.replacement == "__group_move__"
            || self.replacement_type == "group-move"
            || !self.group_moves.is_empty()
    }

    pub fn matches_class(&self, target_key: &str, normalize: fn(&str) -> String) -> bool {
        if self.class_names.iter().any(|c| normalize(c) == target_key) {
            return true;
        }
        self.class_name
            .as_deref()
            .is_some_and(|c| normalize(c) == target_key)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct ClassReleasesResponse {
    pub releases: Vec<ClassRelease>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct ClassRelease {
    pub class_name: String,
    pub date: String,
    pub lessons: Option<Vec<u8>>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct BellScheduleResponse {
    pub default: Option<String>,
    pub overrides: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct RoomReservationsResponse {
    pub reservations: Vec<RoomReservation>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct RoomReservation {
    pub id: String,
    pub date: String,
    pub title: String,
    pub purpose: String,
    pub room: String,
    pub event_class: String,
    pub responsible_teacher: String,
    pub moves: Vec<RoomMove>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct RoomMove {
    pub lesson: Option<u8>,
    pub class_names: Option<Vec<String>>,
    pub teachers: Option<Vec<String>>,
    pub from_room: Option<String>,
    pub to_room: Option<String>,
    pub action: Option<serde_json::Value>,
}

impl RoomMove {
    /// Mirrors JS `!move.action` truthiness check.
    pub fn has_action(&self) -> bool {
        match &self.action {
            None | Some(serde_json::Value::Null) => false,
            Some(serde_json::Value::Bool(b)) => *b,
            Some(serde_json::Value::String(s)) => !s.is_empty(),
            Some(serde_json::Value::Number(n)) => n.as_f64().is_some_and(|v| v != 0.0),
            Some(_) => true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LiveSnapshotPayload {
    pub substitutions: SubstitutionsResponse,
    pub releases: ClassReleasesResponse,
    pub bells: BellScheduleResponse,
    pub reservations: RoomReservationsResponse,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PingRequest {
    pub id: String,
    pub platform: String,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlatformBreakdown {
    pub android: u64,
    pub ios: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StatsResponse {
    pub dau: u64,
    pub wau: u64,
    pub total: u64,
    pub platforms: PlatformBreakdown,
    pub total_platforms: PlatformBreakdown,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BadgeResponse {
    pub schema_version: u8,
    pub label: String,
    pub message: String,
    pub color: String,
    pub cache_seconds: u32,
}
