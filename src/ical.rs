use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};

use crate::models::Task;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedTodo {
    pub uid: String,
    pub title: String,
    pub notes: String,
    pub due_date: Option<String>,
    pub due_time: Option<String>,
    pub start_date: Option<String>,
    pub start_time: Option<String>,
    pub priority: i64,
    pub completed: bool,
    pub recurrence: Option<String>,
    pub parent_uid: Option<String>,
    pub tags: Vec<String>,
    pub place: Option<String>,
}

fn unfold_lines(input: &str) -> Vec<String> {
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = Vec::new();
    for raw in normalized.split('\n') {
        if let Some(rest) = raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(raw.to_string());
    }
    lines
}

fn unescape_text(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') | Some('N') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(',') => out.push(','),
                Some(';') => out.push(';'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn escape_text(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            other => out.push(other),
        }
    }
    out
}

fn split_categories(value: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in value.chars() {
        if escaped {
            current.push('\\');
            current.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ',' {
            parts.push(unescape_text(current.trim()));
            current.clear();
        } else {
            current.push(ch);
        }
    }
    if escaped {
        current.push('\\');
    }
    if !current.trim().is_empty() || !parts.is_empty() {
        parts.push(unescape_text(current.trim()));
    }
    parts.into_iter().filter(|part| !part.is_empty()).collect()
}

fn parse_date_part(value: &str) -> Option<NaiveDate> {
    let value = value.trim();
    if value.len() != 8 || !value.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    NaiveDate::parse_from_str(value, "%Y%m%d").ok()
}

fn parse_datetime_value(value: &str) -> Option<(String, Option<String>)> {
    let value = value.trim();
    if let Some(date) = parse_date_part(value) {
        return Some((date.format("%Y-%m-%d").to_string(), None));
    }
    if let Some(utc_part) = value.strip_suffix('Z') {
        let naive = NaiveDateTime::parse_from_str(utc_part, "%Y%m%dT%H%M%S").ok()?;
        let utc = Utc.from_utc_datetime(&naive);
        let local = utc.with_timezone(&Local);
        return Some((
            local.format("%Y-%m-%d").to_string(),
            Some(local.format("%H:%M").to_string()),
        ));
    }
    if value.len() > 15 && (value[15..].starts_with('+') || value[15..].starts_with('-')) {
        if let Ok(datetime) = DateTime::parse_from_str(value, "%Y%m%dT%H%M%S%z") {
            let local = datetime.with_timezone(&Local);
            return Some((
                local.format("%Y-%m-%d").to_string(),
                Some(local.format("%H:%M").to_string()),
            ));
        }
    }
    if let Ok(naive) = NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%S") {
        return Some((
            naive.format("%Y-%m-%d").to_string(),
            Some(naive.format("%H:%M").to_string()),
        ));
    }
    None
}

fn priority_from_ical(value: &str) -> i64 {
    match value.trim().parse::<i64>().unwrap_or(0) {
        v if (1..=4).contains(&v) => 3,
        5 => 2,
        v if (6..=9).contains(&v) => 1,
        _ => 0,
    }
}

fn priority_to_ical(priority: i64) -> i64 {
    match priority.clamp(0, 3) {
        3 => 1,
        2 => 5,
        1 => 9,
        _ => 0,
    }
}

fn recurrence_from_rrule(value: &str) -> Option<String> {
    for part in value.split(';') {
        let (key, val) = part.split_once('=')?;
        if key.trim().eq_ignore_ascii_case("FREQ") {
            return match val.trim().to_uppercase().as_str() {
                "DAILY" => Some("daily".into()),
                "WEEKLY" => Some("weekly".into()),
                "MONTHLY" => Some("monthly".into()),
                "YEARLY" => Some("yearly".into()),
                _ => None,
            };
        }
    }
    None
}

fn recurrence_to_rrule(recurrence: &str) -> Option<&'static str> {
    match recurrence {
        "daily" => Some("RRULE:FREQ=DAILY"),
        "weekly" => Some("RRULE:FREQ=WEEKLY"),
        "monthly" => Some("RRULE:FREQ=MONTHLY"),
        "yearly" => Some("RRULE:FREQ=YEARLY"),
        _ => None,
    }
}

pub fn parse_vtodo(ics: &str) -> Option<ParsedTodo> {
    let lines = unfold_lines(ics);
    let mut in_todo = false;
    let mut nested_components = 0usize;
    let mut found = false;
    let mut uid = String::new();
    let mut title = String::new();
    let mut notes = String::new();
    let mut due_date = None;
    let mut due_time = None;
    let mut start_date = None;
    let mut start_time = None;
    let mut priority = 0;
    let mut status = None::<String>;
    let mut completed_prop = false;
    let mut percent_complete = 0i64;
    let mut recurrence = None;
    let mut parent_uid = None;
    let mut tags = Vec::new();
    let mut place = None;

    for line in lines {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let upper = line.to_uppercase();
        if upper == "BEGIN:VTODO" {
            if in_todo {
                nested_components += 1;
            } else {
                in_todo = true;
                found = true;
            }
            continue;
        }
        if upper == "END:VTODO" {
            if nested_components > 0 {
                nested_components -= 1;
            } else if in_todo {
                break;
            }
            continue;
        }
        if !in_todo {
            continue;
        }
        if upper.starts_with("BEGIN:") {
            nested_components += 1;
            continue;
        }
        if upper.starts_with("END:") {
            if nested_components > 0 {
                nested_components -= 1;
            }
            continue;
        }
        if nested_components > 0 {
            continue;
        }
        let Some((head, value)) = line.split_once(':') else {
            continue;
        };
        let mut sections = head.split(';');
        let name = sections.next().unwrap_or("").trim().to_uppercase();
        let mut params: Vec<(String, String)> = Vec::new();
        for section in sections {
            if let Some((key, val)) = section.split_once('=') {
                params.push((key.trim().to_uppercase(), val.trim().to_string()));
            }
        }
        match name.as_str() {
            "UID" => uid = unescape_text(value).trim().to_string(),
            "SUMMARY" => title = unescape_text(value),
            "DESCRIPTION" => notes = unescape_text(value),
            "DUE" => {
                if let Some((date, time)) = parse_datetime_value(value) {
                    due_date = Some(date);
                    due_time = time;
                }
            }
            "DTSTART" => {
                if let Some((date, time)) = parse_datetime_value(value) {
                    start_date = Some(date);
                    start_time = time;
                }
            }
            "PRIORITY" => priority = priority_from_ical(value),
            "STATUS" => status = Some(value.trim().to_uppercase()),
            "COMPLETED" => completed_prop = true,
            "PERCENT-COMPLETE" => {
                percent_complete = value.trim().parse::<i64>().unwrap_or(0);
            }
            "RRULE" => recurrence = recurrence_from_rrule(value),
            "RELATED-TO" => {
                let reltype = params
                    .iter()
                    .find(|(key, _)| key == "RELTYPE")
                    .map(|(_, val)| val.to_uppercase());
                if reltype.as_deref().map(|v| v == "PARENT").unwrap_or(true) {
                    parent_uid = Some(unescape_text(value).trim().to_string());
                }
            }
            "CATEGORIES" => {
                for category in split_categories(value) {
                    if !category.is_empty() {
                        tags.push(category);
                    }
                }
            }
            "LOCATION" => {
                let decoded = unescape_text(value);
                if !decoded.trim().is_empty() {
                    place = Some(decoded);
                }
            }
            _ => {}
        }
    }

    if !found {
        return None;
    }
    let completed = status.as_deref() == Some("COMPLETED") || completed_prop || percent_complete >= 100;
    if uid.is_empty() {
        uid = format!("tasks-rs-imported-{}", Utc::now().timestamp_nanos_opt().unwrap_or(0));
    }
    Some(ParsedTodo {
        uid,
        title,
        notes,
        due_date,
        due_time,
        start_date,
        start_time,
        priority,
        completed,
        recurrence,
        parent_uid: parent_uid.filter(|v| !v.is_empty()),
        tags,
        place,
    })
}

fn fold_line(line: &str, out: &mut String) {
    let mut current_len = 0usize;
    for ch in line.chars() {
        let char_len = ch.len_utf8();
        if current_len > 0 && current_len + char_len > 75 {
            out.push_str("\r\n ");
            current_len = 1;
        }
        out.push(ch);
        current_len += char_len;
    }
    out.push_str("\r\n");
}

fn format_date(date: &str) -> Option<String> {
    let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    Some(parsed.format("%Y%m%d").to_string())
}

fn format_utc_datetime(date: &str, time: Option<&str>) -> Option<String> {
    let parsed_date = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let time = time.filter(|value| !value.is_empty())?;
    let parsed_time = NaiveTime::parse_from_str(time, "%H:%M").ok()?;
    let naive = NaiveDateTime::new(parsed_date, parsed_time);
    let local_datetime = Local.from_local_datetime(&naive).earliest()?;
    Some(
        local_datetime
            .with_timezone(&Utc)
            .format("%Y%m%dT%H%M%SZ")
            .to_string(),
    )
}

fn format_due(date: &str, time: Option<&str>) -> Option<String> {
    if let Some(utc) = format_utc_datetime(date, time) {
        return Some(format!("DUE:{utc}"));
    }
    Some(format!("DUE;VALUE=DATE:{}", format_date(date)?))
}

/// Builds a VCALENDAR containing a single VTODO for a local task.
pub fn build_vtodo(
    task: &Task,
    uid: &str,
    parent_uid: Option<&str>,
    tag_names: &[String],
    place_name: Option<&str>,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push("BEGIN:VCALENDAR".into());
    lines.push("VERSION:2.0".into());
    lines.push("PRODID:-//tasks-rs//Tasks Web UI//EN".into());
    lines.push("BEGIN:VTODO".into());
    lines.push(format!("UID:{}", escape_text(uid)));
    lines.push(format!(
        "DTSTAMP:{}",
        Utc::now().format("%Y%m%dT%H%M%SZ")
    ));
    lines.push(format!("SUMMARY:{}", escape_text(&task.title)));
    if !task.notes.is_empty() {
        lines.push(format!("DESCRIPTION:{}", escape_text(&task.notes)));
    }
    if let Some(date) = &task.start_date {
        if let Some(time) = task.start_time.as_deref().filter(|value| !value.is_empty()) {
            if let Some(utc) = format_utc_datetime(date, Some(time)) {
                lines.push(format!("DTSTART:{utc}"));
            }
        } else if let Some(formatted) = format_date(date) {
            lines.push(format!("DTSTART;VALUE=DATE:{formatted}"));
        }
    }
    if let Some(date) = &task.due_date {
        if let Some(due) = format_due(date, task.due_time.as_deref()) {
            lines.push(due);
        }
    }
    let priority = priority_to_ical(task.priority);
    lines.push(format!("PRIORITY:{priority}"));
    if task.completed {
        lines.push("STATUS:COMPLETED".into());
        lines.push("PERCENT-COMPLETE:100".into());
        lines.push(format!("COMPLETED:{}", Utc::now().format("%Y%m%dT%H%M%SZ")));
    } else {
        lines.push("STATUS:NEEDS-ACTION".into());
        lines.push("PERCENT-COMPLETE:0".into());
    }
    if let Some(recurrence) = task.recurrence.as_deref().and_then(recurrence_to_rrule) {
        lines.push(recurrence.into());
    }
    if let Some(parent_uid) = parent_uid.filter(|v| !v.is_empty()) {
        lines.push(format!(
            "RELATED-TO;RELTYPE=PARENT:{}",
            escape_text(parent_uid)
        ));
    }
    if !tag_names.is_empty() {
        let joined = tag_names
            .iter()
            .map(|name| escape_text(name.trim()))
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(",");
        if !joined.is_empty() {
            lines.push(format!("CATEGORIES:{joined}"));
        }
    }
    if let Some(place) = place_name.filter(|v| !v.trim().is_empty()) {
        lines.push(format!("LOCATION:{}", escape_text(place)));
    }
    lines.push("END:VTODO".into());
    lines.push("END:VCALENDAR".into());

    let mut out = String::new();
    for line in lines {
        fold_line(&line, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Task;

    fn sample_task() -> Task {
        Task {
            id: 1,
            list_id: 1,
            parent_id: None,
            title: "Buy milk, eggs & bread".into(),
            notes: "Line one\nLine two".into(),
            due_date: Some("2030-01-02".into()),
            due_time: None,
            start_date: Some("2029-12-30".into()),
            start_time: None,
            start_relative: None,
            priority: 3,
            completed: false,
            recurrence: Some("weekly".into()),
            place_id: Some(1),
            reminders: vec![],
            tags: vec![],
            collapsed: false,
            position: 0,
            created_at: String::new(),
            updated_at: String::new(),
            caldav_uid: None,
            caldav_href: None,
            caldav_etag: None,
            deleted: false,
            sync_dirty: false,
        }
    }

    #[test]
    fn parses_folded_vtodo_with_categories_and_parent() {
        let ics = concat!(
            "BEGIN:VCALENDAR\r\n",
            "VERSION:2.0\r\n",
            "BEGIN:VTODO\r\n",
            "UID:abc-123\r\n",
            "SUMMARY:Buy groc\r\n",
            " eries\r\n",
            "DESCRIPTION:First line\\nSecond\\, line\r\n",
            "DUE;VALUE=DATE:20300102\r\n",
            "DTSTART;VALUE=DATE:20291230\r\n",
            "PRIORITY:1\r\n",
            "STATUS:COMPLETED\r\n",
            "PERCENT-COMPLETE:100\r\n",
            "RRULE:FREQ=WEEKLY\r\n",
            "RELATED-TO;RELTYPE=PARENT:parent-uid\r\n",
            "CATEGORIES:Errands,Home\\, Garden\r\n",
            "LOCATION:Whole Foods Market\r\n",
            "BEGIN:VALARM\r\n",
            "DESCRIPTION:Should not replace task notes\r\n",
            "ACTION:DISPLAY\r\n",
            "END:VALARM\r\n",
            "END:VTODO\r\n",
            "END:VCALENDAR\r\n"
        );
        let parsed = parse_vtodo(ics).expect("parsed todo");
        assert_eq!(parsed.uid, "abc-123");
        assert_eq!(parsed.title, "Buy groceries");
        assert_eq!(parsed.notes, "First line\nSecond, line");
        assert_eq!(parsed.due_date.as_deref(), Some("2030-01-02"));
        assert_eq!(parsed.due_time, None);
        assert_eq!(parsed.start_date.as_deref(), Some("2029-12-30"));
        assert_eq!(parsed.priority, 3);
        assert!(parsed.completed);
        assert_eq!(parsed.recurrence.as_deref(), Some("weekly"));
        assert_eq!(parsed.parent_uid.as_deref(), Some("parent-uid"));
        assert_eq!(parsed.tags, vec!["Errands", "Home, Garden"]);
        assert_eq!(parsed.place.as_deref(), Some("Whole Foods Market"));
    }

    #[test]
    fn round_trips_built_vtodo() {
        let task = sample_task();
        let ics = build_vtodo(
            &task,
            "uid-1@tasks-rs",
            Some("parent-uid"),
            &["Home".into(), "Errands".into()],
            Some("Whole Foods Market"),
        );
        assert!(ics.contains("BEGIN:VCALENDAR\r\n"));
        assert!(ics.contains("DUE;VALUE=DATE:20300102"));
        assert!(ics.contains("RELATED-TO;RELTYPE=PARENT:parent-uid"));
        assert!(ics.contains("RRULE:FREQ=WEEKLY"));
        let parsed = parse_vtodo(&ics).expect("round trip");
        assert_eq!(parsed.uid, "uid-1@tasks-rs");
        assert_eq!(parsed.title, task.title);
        assert_eq!(parsed.notes, task.notes);
        assert_eq!(parsed.due_date, task.due_date);
        assert_eq!(parsed.priority, 3);
        assert_eq!(parsed.recurrence.as_deref(), Some("weekly"));
        assert_eq!(parsed.parent_uid.as_deref(), Some("parent-uid"));
        assert_eq!(parsed.tags, vec!["Home", "Errands"]);
        assert_eq!(parsed.place.as_deref(), Some("Whole Foods Market"));
        assert!(!parsed.completed);
    }

    #[test]
    fn parses_timed_utc_due_date() {
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:t\r\nSUMMARY:Timed\r\nDUE:20300102T153000Z\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
        let parsed = parse_vtodo(ics).expect("parsed todo");
        assert!(parsed.due_date.is_some());
        assert!(parsed.due_time.is_some());
        assert!(parsed.due_date.as_ref().unwrap().len() == 10);
        assert!(parsed.due_time.as_ref().unwrap().len() == 5);
    }
}
