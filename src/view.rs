use std::collections::HashMap;

use chrono::{Datelike, Duration, Local, NaiveDate};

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

pub fn start_display(date: Option<&str>, today: NaiveDate) -> String {
    let Some(date) = date.and_then(parse_date) else {
        return "No start date".into();
    };
    human_date(date, today)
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
    if task.completed {
        return None;
    }
    let date = task.due_date.as_deref().and_then(parse_date)?;
    let time = task.due_time.as_deref().filter(|value| !value.is_empty());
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
    sort: Option<&str>,
) -> String {
    let mut params: Vec<String> = Vec::new();
    params.push(format!("view={}", url_encode(view)));
    if let Some(q) = q.filter(|value| !value.is_empty()) {
        params.push(format!("q={}", url_encode(q)));
    }
    if let Some(task) = task {
        params.push(format!("task={}", url_encode(task)));
    }
    if let Some(sort) = sort.filter(|value| !value.is_empty() && *value != "due") {
        params.push(format!("sort={}", url_encode(sort)));
    }
    format!("/?{}", params.join("&"))
}

/// Ordering used to sort top-level tasks for each sort mode.
pub fn sort_tasks(tasks: &mut [Task], sort: &str) {
    let key_due = |task: &Task| -> (u8, String, String) {
        match &task.due_date {
            Some(date) => (
                0,
                date.clone(),
                task.due_time.clone().unwrap_or_else(|| "99:99".into()),
            ),
            None => (1, String::new(), String::new()),
        }
    };
    tasks.sort_by(|a, b| {
        match sort {
            "priority" => b
                .priority
                .cmp(&a.priority)
                .then_with(|| key_due(a).cmp(&key_due(b))),
            "title" => a
                .title
                .to_lowercase()
                .cmp(&b.title.to_lowercase()),
            "created" => b.id.cmp(&a.id),
            _ => key_due(a)
                .cmp(&key_due(b))
                .then_with(|| b.priority.cmp(&a.priority))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        }
    });
}

pub fn bucket_for(task: &Task, today: NaiveDate, view: &View) -> (&'static str, u8) {
    if task.completed || matches!(view, View::Completed) {
        return ("Completed", 6);
    }
    match task.due_date.as_deref().and_then(parse_date) {
        Some(due) if due < today => ("Overdue", 0),
        Some(due) if due == today => ("Today", 1),
        Some(due) if due == today + Duration::days(1) => ("Tomorrow", 2),
        Some(due) if due <= today + Duration::days(7) => ("Upcoming", 3),
        Some(_) => ("Later", 4),
        None => ("No date", 5),
    }
}
