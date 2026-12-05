use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleResponse {
    pub class_name: String,
    pub date: String,
    pub day_name: String,
    pub lessons: Vec<LessonItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LessonItem {
    pub num: u8,
    pub subject: String,
    pub room: String,
    pub time: String,
    pub replaced: bool,
    pub note: Option<String>,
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

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct SubstitutionsResponse {
    pub substitutions: Vec<Substitution>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct GroupMove {
    pub subject: String,
    pub teacher: String,
    pub from_lesson: Option<u8>,
    pub room: String,
    pub class_names: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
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
    pub replacement_teacher: String,
    pub replacement_type: String,
    pub replacement_subject: String,
    pub reason: String,
    pub arrival_lesson: Option<u8>,
    pub partial_arrival: Option<bool>,
    pub partial_dismissal: Option<bool>,
    pub group_moves: Vec<GroupMove>,
}

impl Substitution {
    pub fn effective_lesson(&self) -> u8 {
        self.replacement_lesson
            .filter(|&n| n > 0)
            .unwrap_or(self.lesson)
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

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ClassReleasesResponse {
    pub releases: Vec<ClassRelease>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct ClassRelease {
    pub class_name: String,
    pub date: String,
    pub lessons: Option<Vec<u8>>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct BellScheduleResponse {
    pub default: Option<String>,
    pub overrides: HashMap<String, String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct RoomReservationsResponse {
    pub reservations: Vec<RoomReservation>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct RoomReservation {
    pub id: String,
    pub date: String,
    pub title: String,
    pub purpose: String,
    pub room: String,
    pub moves: Vec<RoomMove>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct RoomMove {
    pub lesson: Option<u8>,
    pub class_names: Option<Vec<String>>,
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
