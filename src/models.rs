use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TaskList {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub icon: String,
    pub caldav_account_id: Option<i64>,
    pub caldav_url: Option<String>,
    pub caldav_last_error: Option<String>,
    pub last_synced_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CalDavAccount {
    pub id: i64,
    pub name: String,
    pub server_url: String,
    pub username: String,
    pub allow_insecure: bool,
    pub sync_interval_secs: u64,
}

#[derive(Clone, Debug)]
pub struct CalDavAccountSecret {
    pub account: CalDavAccount,
    pub password: String,
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct CalDavAccountInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub server_url: Option<String>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub allow_insecure: Option<bool>,
    #[serde(default)]
    pub sync_interval_secs: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct CalDavAccountUpdateInput {
    #[serde(default)]
    pub sync_interval_secs: Option<u64>,
}

/// A VTODO parsed from a CalDAV resource together with its resource metadata.
#[derive(Clone, Debug, Default)]
pub struct RemoteTodo {
    pub href: String,
    pub etag: Option<String>,
    pub uid: String,
    pub title: String,
    pub notes: String,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub start_date: Option<String>,
    pub start_time: Option<String>,
    pub start_relative: Option<String>,
    pub priority: i64,
    pub completed: bool,
    pub recurrence: Option<String>,
    pub parent_uid: Option<String>,
    pub tags: Vec<String>,
    pub place: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub icon: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Place {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub icon: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Task {
    pub id: i64,
    pub list_id: i64,
    pub parent_id: Option<i64>,
    pub title: String,
    pub notes: String,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub start_date: Option<String>,
    pub start_time: Option<String>,
    pub start_relative: Option<String>,
    pub priority: i64,
    pub completed: bool,
    pub recurrence: Option<String>,
    pub place_id: Option<i64>,
    pub reminders: Vec<String>,
    pub tags: Vec<i64>,
    pub collapsed: bool,
    pub position: i64,
    pub created_at: String,
    pub updated_at: String,
    pub caldav_uid: Option<String>,
    pub caldav_href: Option<String>,
    pub caldav_etag: Option<String>,
    pub deleted: bool,
    #[serde(skip)]
    pub sync_dirty: bool,
}

impl Task {
    pub fn has_due_date(&self) -> bool {
        self.due_date.is_some()
    }
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct SubtaskInput {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub completed: Option<bool>,
}

/// Payload used to create or fully update a task from the editor.
/// The editor always sends the complete task, so absent optional fields clear
/// the stored value.
#[derive(Clone, Debug, Deserialize, Default)]
pub struct TaskInput {
    #[serde(default)]
    pub list_id: Option<i64>,
    #[serde(default)]
    pub parent_id: Option<i64>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub due_date: Option<String>,
    #[serde(default)]
    pub due_time: Option<String>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub start_time: Option<String>,
    #[serde(default)]
    pub start_relative: Option<String>,
    #[serde(default)]
    pub priority: Option<i64>,
    #[serde(default)]
    pub completed: Option<bool>,
    #[serde(default)]
    pub recurrence: Option<String>,
    #[serde(default)]
    pub place_id: Option<i64>,
    #[serde(default)]
    pub reminders: Option<Vec<String>>,
    #[serde(default)]
    pub tags: Option<Vec<i64>>,
    #[serde(default)]
    pub subtasks: Option<Vec<SubtaskInput>>,
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct EntityInput {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct SortQuery {
    #[serde(default)]
    pub sort: Option<String>,
}
