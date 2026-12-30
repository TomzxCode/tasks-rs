use std::collections::HashMap;

use chrono::{Datelike, Duration, Local, NaiveDate, Weekday};
use serde::Serialize;

use crate::models::{Place, Tag, Task, TaskList};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    Today,
    Upcoming,
    All,
    Completed,
    List(i64),
    Tag(i64),
    Place(i64),
    Search,
}

impl View {
    pub fn parse(
        raw: Option<&str>,
        lists: &[TaskList],
        tags: &[Tag],
        places: &[Place],
    ) -> View {
        let default = lists
            .first()
            .map(|list| View::List(list.id))
            .unwrap_or(View::All);
        let Some(raw) = raw else {
            return default;
        };
        match raw {
            "today" => View::Today,
            "upcoming" => View::Upcoming,
            "all" => View::All,
            "completed" => View::Completed,
            "search" => View::Search,
            value => {
                if let Some(id) = value.strip_prefix("list-").and_then(|v| v.parse::<i64>().ok()) {
                    if lists.iter().any(|item| item.id == id) {
                        return View::List(id);
                    }
                    return default;
                }
                if let Some(id) = value.strip_prefix("tag-").and_then(|v| v.parse::<i64>().ok()) {
                    if tags.iter().any(|item| item.id == id) {
                        return View::Tag(id);
                    }
                    return default;
                }
                if let Some(id) = value.strip_prefix("place-").and_then(|v| v.parse::<i64>().ok()) {
                    if places.iter().any(|item| item.id == id) {
                        return View::Place(id);
                    }
                    return default;
                }
                default
            }
        }
    }

    pub fn raw(&self) -> String {
        match self {
            View::Today => "today".into(),
            View::Upcoming => "upcoming".into(),
            View::All => "all".into(),
            View::Completed => "completed".into(),
            View::List(id) => format!("list-{id}"),
            View::Tag(id) => format!("tag-{id}"),
            View::Place(id) => format!("place-{id}"),
            View::Search => "search".into(),
        }
    }

    pub fn title(&self, lists: &[TaskList], tags: &[Tag], places: &[Place]) -> String {
        match self {
            View::Today => "Today".into(),
            View::Upcoming => "Upcoming".into(),
            View::All => "All Tasks".into(),
            View::Completed => "Completed".into(),
            View::Search => "Search".into(),
            View::List(id) => lists
                .iter()
                .find(|item| item.id == *id)
                .map(|item| item.name.clone())
                .unwrap_or_else(|| "Tasks".into()),
            View::Tag(id) => tags
                .iter()
                .find(|item| item.id == *id)
                .map(|item| item.name.clone())
                .unwrap_or_else(|| "Tasks".into()),
            View::Place(id) => places
                .iter()
                .find(|item| item.id == *id)
                .map(|item| item.name.clone())
                .unwrap_or_else(|| "Tasks".into()),
        }
    }

    pub fn entity(&self) -> Option<(&'static str, i64)> {
        match self {
            View::List(id) => Some(("list", *id)),
            View::Tag(id) => Some(("tag", *id)),
            View::Place(id) => Some(("place", *id)),
            _ => None,
        }
    }
}

#[derive(Debug, Default)]
pub struct Counts {
    pub today: i64,
    pub upcoming: i64,
    pub all: i64,
    pub completed: i64,
    pub lists: HashMap<i64, i64>,
    pub tags: HashMap<i64, i64>,
    pub places: HashMap<i64, i64>,
}

pub fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d").ok()
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn compute_counts(tasks: &[Task], today: NaiveDate) -> Counts {
    let mut counts = Counts::default();
    for task in tasks.iter().filter(|task| task.parent_id.is_none()) {
        if task.completed {
            counts.completed += 1;
            continue;
        }
        counts.all += 1;
        if let Some(due) = task.due_date.as_deref().and_then(parse_date) {
            if due <= today {
                counts.today += 1;
            } else {
                counts.upcoming += 1;
            }
        }
        *counts.lists.entry(task.list_id).or_insert(0) += 1;
        for tag in &task.tags {
            *counts.tags.entry(*tag).or_insert(0) += 1;
        }
        if let Some(place) = task.place_id {
            *counts.places.entry(place).or_insert(0) += 1;
        }
    }
    counts
}

pub fn task_matches_view(task: &Task, view: &View, query: &str, today: NaiveDate) -> bool {
    match view {
        View::Search => {
            let needle = query.trim().to_lowercase();
            if needle.is_empty() {
                return false;
            }
            task.title.to_lowercase().contains(&needle)
                || task.notes.to_lowercase().contains(&needle)
        }
        View::Completed => task.completed,
        View::Today => {
            !task.completed
                && task
                    .due_date
                    .as_deref()
                    .and_then(parse_date)
                    .is_some_and(|due| due <= today)
        }
        View::Upcoming => {
            !task.completed
                && task
                    .due_date
                    .as_deref()
                    .and_then(parse_date)
                    .is_some_and(|due| due > today)
        }
        View::All => !task.completed,
        View::List(id) => !task.completed && task.list_id == *id,
        View::Tag(id) => !task.completed && task.tags.contains(id),
        View::Place(id) => !task.completed && task.place_id == Some(*id),
    }
}

pub fn format_time_12(time: &str) -> String {
    let mut parts = time.split(':');
    let hour: u32 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let minute: u32 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
    let hour = hour % 24;
    let suffix = if hour < 12 { "AM" } else { "PM" };
    let display_hour = match hour % 12 {
        0 => 12,
        value => value,
    };
    format!("{display_hour}:{minute:02} {suffix}")
}

pub fn human_date(date: NaiveDate, today: NaiveDate) -> String {
    if date == today {
        "Today".into()
    } else if date == today + Duration::days(1) {
        "Tomorrow".into()
    } else if date == today - Duration::days(1) {
        "Yesterday".into()
    } else if date.year() == today.year() {
        format!("{} {}", date.format("%b"), date.day())
    } else {
        format!("{} {}, {}", date.format("%b"), date.day(), date.year())
    }
}

pub fn due_display(date: Option<&str>, time: Option<&str>, today: NaiveDate) -> String {
    let Some(date) = date.and_then(parse_date) else {
        return "No due date".into();
    };
    let base = human_date(date, today);
    match time.filter(|value| !value.is_empty()) {
        Some(time) => format!("{base} at {}", format_time_12(time)),
        None => base,
    }
}

pub fn normalize_start_relative(value: Option<&str>) -> Option<&'static str> {
    match value.map(str::trim) {
        Some("due_date") => Some("due_date"),
        Some("due_time") => Some("due_time"),
        Some("day_before_due") => Some("day_before_due"),
        Some("week_before_due") => Some("week_before_due"),
        _ => None,
    }
}

pub fn resolve_start_values(
    relative: &str,
    due_date: Option<&str>,
    due_time: Option<&str>,
    chosen_time: Option<&str>,
) -> (Option<String>, Option<String>) {
    let Some(due) = due_date.and_then(parse_date) else {
        return (None, None);
    };
    let due_time = due_time
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let chosen_time = chosen_time
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    match relative {
        "due_time" => (
            Some(due.format("%Y-%m-%d").to_string()),
            due_time,
        ),
        "due_date" => (Some(due.format("%Y-%m-%d").to_string()), chosen_time),
        "day_before_due" => (
            Some((due - Duration::days(1)).format("%Y-%m-%d").to_string()),
            chosen_time,
        ),
        "week_before_due" => (
            Some((due - Duration::days(7)).format("%Y-%m-%d").to_string()),
            chosen_time,
        ),
        _ => (None, None),
    }
}

pub fn start_display(
    date: Option<&str>,
    time: Option<&str>,
    relative: Option<&str>,
    _due_date: Option<&str>,
    _due_time: Option<&str>,
    today: NaiveDate,
) -> String {
    let time = time.map(str::trim).filter(|value| !value.is_empty());
    if let Some(relative) = normalize_start_relative(relative) {
        let label = match relative {
            "due_date" => "Due date",
            "due_time" => "Due time",
            "day_before_due" => "Day before due",
            "week_before_due" => "Week before due",
            _ => "No start date",
        };
        if relative == "due_time" {
            return label.into();
        }
        return match time {
            Some(time) => format!("{label} {}", format_time_12(time)),
            None => label.into(),
        };
    }
    let Some(date) = date.and_then(parse_date) else {
        return "No start date".into();
    };
    let base = human_date(date, today);
    match time {
        Some(time) => format!("{base} {}", format_time_12(time)),
        None => base,
    }
}

pub fn is_recurring(task: &Task) -> bool {
    task.recurrence
        .as_deref()
        .map(|value| !value.trim().is_empty())
        .unwrap_or(false)
}

pub fn recurrence_display(recurrence: Option<&str>) -> String {
    match recurrence {
        Some("daily") => "Daily".into(),
        Some("weekly") => "Weekly".into(),
        Some("monthly") => "Monthly".into(),
        Some("yearly") => "Yearly".into(),
        Some(other) if !other.is_empty() => other.to_string(),
        _ => "Does not repeat".into(),
    }
}

pub fn reminder_display(value: &str, today: NaiveDate) -> String {
    let (date_part, time_part) = value.split_once('T').unwrap_or((value, ""));
    let Some(date) = parse_date(date_part) else {
        return value.to_string();
    };
    let base = human_date(date, today);
    if time_part.is_empty() {
        base
    } else {
        format!("{base} at {}", format_time_12(time_part))
    }
}

pub fn is_overdue(task: &Task, today: NaiveDate) -> bool {
    !task.completed
        && task
            .due_date
            .as_deref()
            .and_then(parse_date)
            .is_some_and(|due| due < today)
}

/// Returns the right-aligned due label on a task row and whether it is overdue.
pub fn row_due_label(
    task: &Task,
    today: NaiveDate,
    sort_due: bool,
) -> Option<(String, bool)> {
    let date = task.due_date.as_deref().and_then(parse_date)?;
    let time = task.due_time.as_deref().filter(|value| !value.is_empty());
    if task.completed {
        let base = human_date(date, today);
        let label = match time {
            Some(time) => format!("{base} {}", format_time_12(time)),
            None => base,
        };
        return Some((label, false));
    }
    if date < today {
        let days = (today - date).num_days();
        let label = if days == 1 {
            "Yesterday".to_string()
        } else {
            format!("{days} days ago")
        };
        return Some((label, true));
    }
    if sort_due {
        if let Some(time) = time {
            return Some((format_time_12(time), false));
        }
        if date > today + Duration::days(1) {
            return Some((human_date(date, today), false));
        }
        None
    } else if let Some(time) = time {
        Some((format!("{} {}", human_date(date, today), format_time_12(time)), false))
    } else {
        Some((human_date(date, today), false))
    }
}

pub fn content_color(hex: &str) -> &'static str {
    let rgb = parse_hex(hex).unwrap_or((128, 128, 128));
    let luminance = (0.299 * rgb.0 as f32 + 0.587 * rgb.1 as f32 + 0.114 * rgb.2 as f32) / 255.0;
    if luminance > 0.62 {
        "#1A1C1E"
    } else {
        "#FFFFFF"
    }
}

pub fn parse_hex(hex: &str) -> Option<(u8, u8, u8)> {
    let value = hex.trim().trim_start_matches('#');
    if value.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&value[0..2], 16).ok()?;
    let g = u8::from_str_radix(&value[2..4], 16).ok()?;
    let b = u8::from_str_radix(&value[4..6], 16).ok()?;
    Some((r, g, b))
}

pub fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else if ch == ' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

pub fn build_url(
    view: &str,
    q: Option<&str>,
    task: Option<&str>,
    _sort: Option<&str>,
) -> String {
    let mut params: Vec<String> = Vec::new();
    params.push(format!("view={}", url_encode(view)));
    if let Some(q) = q.filter(|value| !value.is_empty()) {
        params.push(format!("q={}", url_encode(q)));
    }
    if let Some(task) = task {
        params.push(format!("task={}", url_encode(task)));
    }
    format!("/?{}", params.join("&"))
}

#[derive(Clone, Debug, Serialize)]
pub struct SortSettings {
    pub sort: String,
    pub sort_asc: bool,
    pub group: String,
    pub group_asc: bool,
    pub subtask_sort: String,
    pub subtask_asc: bool,
    pub completed_sort: String,
    pub completed_asc: bool,
    pub show_completed: bool,
    pub show_completed_subtasks: bool,
    pub completed_at_bottom: bool,
    pub show_unstarted: bool,
}

impl Default for SortSettings {
    fn default() -> Self {
        Self {
            sort: "due".into(),
            sort_asc: true,
            group: "due".into(),
            group_asc: true,
            subtask_sort: "manual".into(),
            subtask_asc: true,
            completed_sort: "completed".into(),
            completed_asc: false,
            show_completed: false,
            show_completed_subtasks: true,
            completed_at_bottom: true,
            show_unstarted: true,
        }
    }
}

pub fn normalize_sort_mode(value: &str) -> &'static str {
    match value {
        "due" | "start" | "priority" | "title" | "updated" | "created" | "list" | "auto"
        | "manual" => match value {
            "due" => "due",
            "start" => "start",
            "priority" | "importance" => "priority",
            "title" | "alpha" => "title",
            "updated" | "modified" => "updated",
            "created" => "created",
            "list" => "list",
            "auto" => "auto",
            _ => "manual",
        },
        _ => "due",
    }
}

pub fn normalize_group_mode(value: &str) -> &'static str {
    match value {
        "none" => "none",
        "due" => "due",
        "start" => "start",
        "priority" | "importance" => "priority",
        "updated" | "modified" => "updated",
        "created" => "created",
        "list" => "list",
        _ => "due",
    }
}

pub fn normalize_subtask_sort(value: &str) -> &'static str {
    match value {
        "manual" | "due" | "start" | "priority" | "title" | "updated" | "created" | "auto" => {
            match value {
                "manual" => "manual",
                "due" => "due",
                "start" => "start",
                "priority" | "importance" => "priority",
                "title" | "alpha" => "title",
                "updated" | "modified" => "updated",
                "created" => "created",
                _ => "auto",
            }
        }
        _ => "manual",
    }
}

pub fn normalize_completed_sort(value: &str) -> &'static str {
    match value {
        "completed" => "completed",
        "due" => "due",
        "start" => "start",
        "priority" | "importance" => "priority",
        "title" | "alpha" => "title",
        "updated" | "modified" => "updated",
        "created" => "created",
        _ => "completed",
    }
}

pub fn default_sort_ascending(mode: &str) -> bool {
    !matches!(mode, "updated" | "created" | "priority")
}

pub fn default_group_ascending(mode: &str) -> bool {
    !matches!(mode, "updated" | "created" | "priority")
}

pub fn default_subtask_ascending(mode: &str) -> bool {
    !matches!(mode, "updated" | "created" | "priority")
}

pub fn default_completed_ascending(mode: &str) -> bool {
    !matches!(mode, "completed" | "updated" | "created" | "priority")
}

fn parse_bool_setting(value: Option<&String>, default: bool) -> bool {
    match value.map(|v| v.trim().to_ascii_lowercase()) {
        Some(value) if matches!(value.as_str(), "1" | "true" | "yes" | "on") => true,
        Some(value) if matches!(value.as_str(), "0" | "false" | "no" | "off") => false,
        _ => default,
    }
}

impl SortSettings {
    pub fn from_map(map: &HashMap<String, String>) -> Self {
        let defaults = Self::default();
        let sort = map
            .get("sort")
            .map(|value| normalize_sort_mode(value))
            .unwrap_or("due");
        let group = map
            .get("group")
            .map(|value| normalize_group_mode(value))
            .unwrap_or("due");
        let subtask_sort = map
            .get("subtask_sort")
            .map(|value| normalize_subtask_sort(value))
            .unwrap_or("manual");
        let completed_sort = map
            .get("completed_sort")
            .map(|value| normalize_completed_sort(value))
            .unwrap_or("completed");
        Self {
            sort: sort.to_string(),
            sort_asc: parse_bool_setting(map.get("sort_asc"), default_sort_ascending(sort)),
            group: group.to_string(),
            group_asc: parse_bool_setting(map.get("group_asc"), default_group_ascending(group)),
            subtask_sort: subtask_sort.to_string(),
            subtask_asc: parse_bool_setting(
                map.get("subtask_asc"),
                default_subtask_ascending(subtask_sort),
            ),
            completed_sort: completed_sort.to_string(),
            completed_asc: parse_bool_setting(
                map.get("completed_asc"),
                default_completed_ascending(completed_sort),
            ),
            show_completed: parse_bool_setting(map.get("show_completed"), defaults.show_completed),
            show_completed_subtasks: parse_bool_setting(
                map.get("show_completed_subtasks"),
                defaults.show_completed_subtasks,
            ),
            completed_at_bottom: parse_bool_setting(
                map.get("completed_at_bottom"),
                defaults.completed_at_bottom,
            ),
            show_unstarted: parse_bool_setting(map.get("show_unstarted"), defaults.show_unstarted),
        }
    }

    pub fn load(conn: &rusqlite::Connection) -> rusqlite::Result<Self> {
        let map = crate::db::all_settings(conn)?;
        Ok(Self::from_map(&map))
    }
}

fn order_with_dir(order: std::cmp::Ordering, ascending: bool) -> std::cmp::Ordering {
    if ascending {
        order
    } else {
        order.reverse()
    }
}

fn compare_optional_date(
    a: Option<NaiveDate>,
    b: Option<NaiveDate>,
    ascending: bool,
) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (Some(a), Some(b)) => order_with_dir(a.cmp(&b), ascending),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn due_key(task: &Task) -> Option<(NaiveDate, String)> {
    task.due_date.as_deref().and_then(parse_date).map(|date| {
        (
            date,
            task.due_time
                .clone()
                .unwrap_or_else(|| "99:99".to_string()),
        )
    })
}

fn compare_due(a: &Task, b: &Task, ascending: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (due_key(a), due_key(b)) {
        (Some(a), Some(b)) => order_with_dir(a.cmp(&b), ascending),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

pub fn compare_tasks(
    a: &Task,
    b: &Task,
    mode: &str,
    ascending: bool,
    list_names: &HashMap<i64, String>,
) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match mode {
        "due" | "auto" => compare_due(a, b, ascending)
            .then_with(|| order_with_dir(b.priority.cmp(&a.priority), true))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        "start" => compare_optional_date(
            a.start_date.as_deref().and_then(parse_date),
            b.start_date.as_deref().and_then(parse_date),
            ascending,
        )
        .then_with(|| compare_due(a, b, true)),
        "priority" => order_with_dir(a.priority.cmp(&b.priority), ascending)
            .then_with(|| compare_due(a, b, true))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        "title" => order_with_dir(
            a.title.to_lowercase().cmp(&b.title.to_lowercase()),
            ascending,
        ),
        "updated" | "completed" => order_with_dir(
            a.updated_at.cmp(&b.updated_at).then_with(|| a.id.cmp(&b.id)),
            ascending,
        ),
        "created" => order_with_dir(
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id)),
            ascending,
        ),
        "list" => {
            let name_a = list_names
                .get(&a.list_id)
                .map(|name| name.to_lowercase())
                .unwrap_or_default();
            let name_b = list_names
                .get(&b.list_id)
                .map(|name| name.to_lowercase())
                .unwrap_or_default();
            order_with_dir(name_a.cmp(&name_b), ascending)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        }
        "manual" => order_with_dir(
            a.position
                .cmp(&b.position)
                .then_with(|| a.id.cmp(&b.id)),
            ascending,
        ),
        _ => Ordering::Equal,
    }
}

pub fn sort_tasks_by(
    tasks: &mut [Task],
    mode: &str,
    ascending: bool,
    list_names: &HashMap<i64, String>,
) {
    tasks.sort_by(|a, b| {
        compare_tasks(a, b, mode, ascending, list_names)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn weekday_full_name(date: NaiveDate) -> &'static str {
    match date.weekday() {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    }
}

/// Matches the Tasks mobile app HeaderFormatter relative day text:
/// today, tomorrow, yesterday, the weekday name within six days, then a full
/// date with weekday and the current year omitted.
pub fn relative_day_label(date: NaiveDate, today: NaiveDate) -> String {
    let diff = (date - today).num_days();
    if diff == 0 {
        return "today".into();
    }
    if diff == 1 {
        return "tomorrow".into();
    }
    if diff == -1 {
        return "yesterday".into();
    }
    if diff.abs() <= 6 {
        return weekday_full_name(date).into();
    }
    let year = if date.year() == today.year() {
        String::new()
    } else {
        format!(", {}", date.year())
    };
    format!(
        "{}, {} {}{}",
        weekday_full_name(date),
        date.format("%B"),
        date.day(),
        year
    )
}

pub fn group_bucket(
    task: &Task,
    group_mode: &str,
    today: NaiveDate,
    list_names: &HashMap<i64, String>,
) -> (String, String) {
    match group_mode {
        "due" => match task.due_date.as_deref().and_then(parse_date) {
            None => ("9999-12-31".into(), "No due date".into()),
            Some(due) if due < today => ("0000-00-00".into(), "Overdue".into()),
            Some(due) => (
                due.format("%Y-%m-%d").to_string(),
                format!("Due {}", relative_day_label(due, today)),
            ),
        },
        "start" => match task.start_date.as_deref().and_then(parse_date) {
            None => ("9999-12-31".into(), "No start date".into()),
            Some(start) => (
                start.format("%Y-%m-%d").to_string(),
                format!("Start {}", relative_day_label(start, today)),
            ),
        },
        "priority" => {
            let label = match task.priority.clamp(0, 3) {
                3 => "High priority",
                2 => "Medium priority",
                1 => "Low priority",
                _ => "No priority",
            };
            (format!("{:02}", task.priority.clamp(0, 3)), label.into())
        }
        "updated" | "created" => {
            let raw = if group_mode == "updated" {
                &task.updated_at
            } else {
                &task.created_at
            };
            let date_part: String = raw.chars().take(10).collect();
            match parse_date(&date_part) {
                Some(date) => {
                    let prefix = if group_mode == "updated" {
                        "Modified"
                    } else {
                        "Created"
                    };
                    (
                        date_part,
                        format!("{prefix} {}", relative_day_label(date, today)),
                    )
                }
                None => ("9999-12-31".into(), "No date".into()),
            }
        }
        "list" => {
            let name = list_names
                .get(&task.list_id)
                .cloned()
                .unwrap_or_else(|| "No list".into());
            (name.to_lowercase(), name)
        }
        _ => (String::new(), String::new()),
    }
}
