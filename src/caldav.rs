use std::collections::{HashMap, HashSet};
use std::time::Duration;

use axum::http::StatusCode;
use chrono::Local;
use reqwest::{Client, Method, Url};
use roxmltree::Document;
use serde::Serialize;

use crate::db;
use crate::ical::{build_vtodo, parse_vtodo};
use crate::models::{
    CalDavAccount, CalDavAccountInput, CalDavAccountSecret, RemoteTodo, Task, TaskList,
};
use crate::AppState;

#[derive(Debug)]
pub enum CalDavError {
    BadRequest(String),
    Unauthorized(String),
    NotFound(String),
    Upstream(String),
    Internal(String),
}

impl CalDavError {
    pub fn message(&self) -> String {
        match self {
            CalDavError::BadRequest(message)
            | CalDavError::Unauthorized(message)
            | CalDavError::NotFound(message)
            | CalDavError::Upstream(message)
            | CalDavError::Internal(message) => message.clone(),
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            CalDavError::BadRequest(_) => StatusCode::BAD_REQUEST,
            CalDavError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
            CalDavError::NotFound(_) => StatusCode::NOT_FOUND,
            CalDavError::Upstream(_) => StatusCode::BAD_GATEWAY,
            CalDavError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

#[derive(Clone, Debug)]
struct Auth {
    server_url: String,
    username: String,
    password: String,
}

impl Auth {
    fn from_secret(secret: &CalDavAccountSecret) -> Self {
        Self {
            server_url: secret.account.server_url.clone(),
            username: secret.account.username.clone(),
            password: secret.password.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct DiscoveredCalendar {
    pub url: String,
    pub name: String,
    pub color: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SyncStats {
    pub lists: usize,
    pub synced: usize,
    pub failed: usize,
    pub created: usize,
    pub updated: usize,
    pub deleted: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ListSyncResult {
    pub created: usize,
    pub updated: usize,
    pub deleted: usize,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConnectedAccount {
    pub account: CalDavAccount,
    pub lists: Vec<TaskList>,
    pub sync: SyncStats,
}

fn method(name: &str) -> Method {
    Method::from_bytes(name.as_bytes()).expect("valid HTTP method")
}

fn build_client(allow_insecure: bool) -> Result<Client, CalDavError> {
    Client::builder()
        .timeout(Duration::from_secs(45))
        .connect_timeout(Duration::from_secs(15))
        .danger_accept_invalid_certs(allow_insecure)
        .build()
        .map_err(|error| CalDavError::Internal(format!("Failed to build HTTP client: {error}")))
}

fn status_error(status: reqwest::StatusCode, body: &str) -> CalDavError {
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return CalDavError::Unauthorized(
            "CalDAV authentication failed. Check the username and password.".into(),
        );
    }
    let detail = body.trim();
    if detail.is_empty() {
        CalDavError::Upstream(format!("CalDAV server returned HTTP {status}"))
    } else {
        CalDavError::Upstream(format!(
            "CalDAV server returned HTTP {status}: {}",
            detail.chars().take(200).collect::<String>()
        ))
    }
}

async fn propfind(
    client: &Client,
    auth: &Auth,
    url: &str,
    depth: &str,
    body: &str,
) -> Result<(String, Url), CalDavError> {
    let response = client
        .request(method("PROPFIND"), url)
        .basic_auth(&auth.username, Some(&auth.password))
        .header("Depth", depth)
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(body.to_string())
        .send()
        .await
        .map_err(|error| CalDavError::Upstream(format!("CalDAV request failed: {error}")))?;
    let status = response.status();
    let final_url = response.url().clone();
    let text = response.text().await.unwrap_or_default();
    if status.is_success() {
        Ok((text, final_url))
    } else {
        Err(status_error(status, &text))
    }
}

fn href_for_property(doc: &Document<'_>, property: &str) -> Option<String> {
    for node in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == property)
    {
        if let Some(href) = node
            .descendants()
            .find(|child| child.is_element() && child.tag_name().name() == "href")
        {
            if let Some(text) = href.text() {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed.to_string());
                }
            }
        }
    }
    None
}

fn resolve_url(base: &Url, href: &str) -> Result<String, CalDavError> {
    base.join(href.trim())
        .map(|url| url.to_string())
        .map_err(|error| CalDavError::BadRequest(format!("Invalid CalDAV URL: {error}")))
}

fn normalize_color(value: Option<&str>) -> String {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return "#2196F3".into();
    };
    let trimmed = value.split('#').nth(1).unwrap_or(value).trim();
    if trimmed.len() >= 6 && trimmed[..6].chars().all(|c| c.is_ascii_hexdigit()) {
        format!("#{}", &trimmed[..6])
    } else {
        "#2196F3".into()
    }
}

fn response_calendar(response: &roxmltree::Node<'_, '_>, base: &Url) -> Option<DiscoveredCalendar> {
    let href = response
        .children()
        .find(|node| node.is_element() && node.tag_name().name() == "href")?
        .text()?
        .trim()
        .to_string();
    if href.is_empty() {
        return None;
    }
    let mut is_calendar = false;
    let mut supports_todo = true;
    let mut displayname: Option<String> = None;
    let mut color: Option<String> = None;

    for propstat in response
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "propstat")
    {
        let ok_status = propstat
            .children()
            .find(|node| node.is_element() && node.tag_name().name() == "status")
            .and_then(|node| node.text())
            .map(|text| text.contains("200"))
            .unwrap_or(true);
        if !ok_status {
            continue;
        }
        let Some(prop) = propstat
            .children()
            .find(|node| node.is_element() && node.tag_name().name() == "prop")
        else {
            continue;
        };
        for node in prop.descendants().filter(|node| node.is_element()) {
            match node.tag_name().name() {
                "calendar" => is_calendar = true,
                "displayname" => {
                    if let Some(text) = node.text() {
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            displayname = Some(trimmed.to_string());
                        }
                    }
                }
                "calendar-color" => {
                    if let Some(text) = node.text() {
                        color = Some(text.trim().to_string());
                    }
                }
                "supported-calendar-component-set" => {
                    let comps: Vec<String> = node
                        .descendants()
                        .filter(|child| child.is_element() && child.tag_name().name() == "comp")
                        .filter_map(|child| child.attribute("name").map(str::to_string))
                        .collect();
                    if !comps.is_empty() {
                        supports_todo = comps.iter().any(|name| name.eq_ignore_ascii_case("VTODO"));
                    }
                }
                _ => {}
            }
        }
    }
    if !is_calendar || !supports_todo {
        return None;
    }
    let mut url = resolve_url(base, &href).ok()?;
    if !url.ends_with('/') {
        url.push('/');
    }
    let name = displayname.unwrap_or_else(|| {
        url.trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|segment| !segment.is_empty())
            .unwrap_or("Calendar")
            .to_string()
    });
    Some(DiscoveredCalendar {
        url,
        name,
        color: normalize_color(color.as_deref()),
    })
}

async fn list_calendars(
    client: &Client,
    auth: &Auth,
    home_url: &Url,
) -> Result<Vec<DiscoveredCalendar>, CalDavError> {
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:ical="http://apple.com/ns/ical/">
  <d:prop>
    <d:resourcetype/>
    <d:displayname/>
    <ical:calendar-color/>
    <c:supported-calendar-component-set/>
  </d:prop>
</d:propfind>"#;
    let (xml, response_url) = propfind(client, auth, home_url.as_str(), "1", body).await?;
    let doc = Document::parse(&xml)
        .map_err(|error| CalDavError::Upstream(format!("Invalid CalDAV response: {error}")))?;
    let mut calendars = Vec::new();
    for response in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        if let Some(calendar) = response_calendar(&response, &response_url) {
            if !calendars.iter().any(|item: &DiscoveredCalendar| item.url == calendar.url) {
                calendars.push(calendar);
            }
        }
    }
    Ok(calendars)
}

async fn discover_single_calendar(
    client: &Client,
    auth: &Auth,
    url: &Url,
) -> Result<Option<DiscoveredCalendar>, CalDavError> {
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:ical="http://apple.com/ns/ical/">
  <d:prop>
    <d:resourcetype/>
    <d:displayname/>
    <ical:calendar-color/>
    <c:supported-calendar-component-set/>
  </d:prop>
</d:propfind>"#;
    let (xml, response_url) = propfind(client, auth, url.as_str(), "0", body).await?;
    let doc = Document::parse(&xml)
        .map_err(|error| CalDavError::Upstream(format!("Invalid CalDAV response: {error}")))?;
    for response in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        if let Some(calendar) = response_calendar(&response, &response_url) {
            return Ok(Some(calendar));
        }
    }
    Ok(None)
}

async fn discover_calendars(
    client: &Client,
    auth: &Auth,
) -> Result<Vec<DiscoveredCalendar>, CalDavError> {
    let base = Url::parse(&auth.server_url)
        .map_err(|error| CalDavError::BadRequest(format!("Invalid server URL: {error}")))?;
    let base_href = base.as_str().to_string();
    let principal_body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:current-user-principal/>
    <c:calendar-home-set/>
  </d:prop>
</d:propfind>"#;
    let (xml, root_url) = match propfind(client, auth, &base_href, "0", principal_body).await {
        Ok(result) => result,
        Err(first_error) => {
            let Ok(well_known) = base.join("/.well-known/caldav") else {
                return Err(first_error);
            };
            if well_known.as_str() == base_href {
                return Err(first_error);
            }
            match propfind(client, auth, well_known.as_str(), "0", principal_body).await {
                Ok(result) => result,
                Err(_) => return Err(first_error),
            }
        }
    };
    let doc = Document::parse(&xml)
        .map_err(|error| CalDavError::Upstream(format!("Invalid CalDAV response: {error}")))?;
    let principal = href_for_property(&doc, "current-user-principal");
    let mut home: Option<(String, Url)> = href_for_property(&doc, "calendar-home-set")
        .map(|href| (href, root_url.clone()));

    if let Some(principal_href) = principal {
        let principal_url = Url::parse(&resolve_url(&root_url, &principal_href)?)
            .map_err(|error| CalDavError::BadRequest(format!("Invalid principal URL: {error}")))?;
        let home_body = r#"<?xml version="1.0" encoding="utf-8"?>
<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop><c:calendar-home-set/></d:prop>
</d:propfind>"#;
        let (home_xml, principal_final) =
            propfind(client, auth, principal_url.as_str(), "0", home_body).await?;
        let home_doc = Document::parse(&home_xml)
            .map_err(|error| CalDavError::Upstream(format!("Invalid CalDAV response: {error}")))?;
        if let Some(href) = href_for_property(&home_doc, "calendar-home-set") {
            home = Some((href, principal_final));
        }
    }

    let mut home_url = match home {
        Some((href, base_for_home)) => Url::parse(&resolve_url(&base_for_home, &href)?)
            .map_err(|error| CalDavError::BadRequest(format!("Invalid calendar home URL: {error}")))?,
        None => root_url.clone(),
    };
    if !home_url.path().ends_with('/') {
        let separator = !home_url.path().is_empty();
        let path = format!("{}{}", home_url.path(), if separator { "/" } else { "" });
        home_url.set_path(&path);
    }
    let mut calendars = list_calendars(client, auth, &home_url).await?;
    if calendars.is_empty() {
        if let Some(single) = discover_single_calendar(client, auth, &root_url).await? {
            calendars.push(single);
        } else if root_url != base {
            if let Some(single) = discover_single_calendar(client, auth, &base).await? {
                calendars.push(single);
            }
        }
    }
    if calendars.is_empty() {
        return Err(CalDavError::Upstream(
            "No CalDAV calendars supporting tasks were found on this server.".into(),
        ));
    }
    Ok(calendars)
}

fn parse_multistatus_items(xml: &str, collection_url: &str) -> Result<Vec<RemoteTodo>, CalDavError> {
    let base = Url::parse(collection_url)
        .map_err(|error| CalDavError::BadRequest(format!("Invalid collection URL: {error}")))?;
    let doc = Document::parse(xml)
        .map_err(|error| CalDavError::Upstream(format!("Invalid CalDAV response: {error}")))?;
    let mut items = Vec::new();
    for response in doc
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name() == "response")
    {
        let Some(href) = response
            .children()
            .find(|node| node.is_element() && node.tag_name().name() == "href")
            .and_then(|node| node.text())
            .map(|text| text.trim().to_string())
            .filter(|href| !href.is_empty())
        else {
            continue;
        };
        let mut etag: Option<String> = None;
        let mut data: Option<String> = None;
        for propstat in response
            .children()
            .filter(|node| node.is_element() && node.tag_name().name() == "propstat")
        {
            let ok_status = propstat
                .children()
                .find(|node| node.is_element() && node.tag_name().name() == "status")
                .and_then(|node| node.text())
                .map(|text| text.contains("200"))
                .unwrap_or(true);
            if !ok_status {
                continue;
            }
            let Some(prop) = propstat
                .children()
                .find(|node| node.is_element() && node.tag_name().name() == "prop")
            else {
                continue;
            };
            for node in prop.descendants().filter(|node| node.is_element()) {
                match node.tag_name().name() {
                    "getetag" => {
                        if let Some(text) = node.text() {
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                etag = Some(trimmed.to_string());
                            }
                        }
                    }
                    "calendar-data" => {
                        let text = node
                            .children()
                            .filter_map(|child| child.text())
                            .collect::<String>();
                        if !text.trim().is_empty() {
                            data = Some(text);
                        }
                    }
                    _ => {}
                }
            }
        }
        let Some(ics) = data else {
            continue;
        };
        let Some(parsed) = parse_vtodo(&ics) else {
            continue;
        };
        let href = resolve_url(&base, &href)?;
        items.push(RemoteTodo {
            href,
            etag,
            uid: parsed.uid,
            title: parsed.title,
            notes: parsed.notes,
            due_date: parsed.due_date,
            due_time: parsed.due_time,
            start_date: parsed.start_date,
            priority: parsed.priority,
            completed: parsed.completed,
            recurrence: parsed.recurrence,
            parent_uid: parsed.parent_uid,
            tags: parsed.tags,
            place: parsed.place,
        });
    }
    Ok(items)
}

async fn fetch_remote_todos(
    client: &Client,
    auth: &Auth,
    collection_url: &str,
) -> Result<Vec<RemoteTodo>, CalDavError> {
    let body = r#"<?xml version="1.0" encoding="utf-8"?>
<c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:prop>
    <d:getetag/>
    <c:calendar-data/>
  </d:prop>
  <c:filter>
    <c:comp-filter name="VCALENDAR">
      <c:comp-filter name="VTODO"/>
    </c:comp-filter>
  </c:filter>
</c:calendar-query>"#;
    let response = client
        .request(method("REPORT"), collection_url)
        .basic_auth(&auth.username, Some(&auth.password))
        .header("Depth", "1")
        .header("Content-Type", "application/xml; charset=utf-8")
        .body(body.to_string())
        .send()
        .await
        .map_err(|error| CalDavError::Upstream(format!("CalDAV report failed: {error}")))?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(status_error(status, &text));
    }
    parse_multistatus_items(&text, collection_url)
}

enum PutOutcome {
    Ok(Option<String>),
    Conflict,
    NotFound,
    Failed(String),
}

async fn put_todo(
    client: &Client,
    auth: &Auth,
    url: &str,
    ics: &str,
    if_match: Option<&str>,
    if_none_match: bool,
) -> Result<PutOutcome, CalDavError> {
    let mut request = client
        .request(method("PUT"), url)
        .basic_auth(&auth.username, Some(&auth.password))
        .header("Content-Type", "text/calendar; charset=utf-8")
        .body(ics.to_string());
    if let Some(etag) = if_match {
        request = request.header("If-Match", etag);
    }
    if if_none_match {
        request = request.header("If-None-Match", "*");
    }
    let response = request
        .send()
        .await
        .map_err(|error| CalDavError::Upstream(format!("CalDAV upload failed: {error}")))?;
    let status = response.status();
    if status.is_success() {
        let etag = response
            .headers()
            .get("etag")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        return Ok(PutOutcome::Ok(etag));
    }
    if status == reqwest::StatusCode::PRECONDITION_FAILED {
        return Ok(PutOutcome::Conflict);
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Ok(PutOutcome::NotFound);
    }
    let text = response.text().await.unwrap_or_default();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(status_error(status, &text));
    }
    Ok(PutOutcome::Failed(format!(
        "CalDAV upload returned HTTP {status}"
    )))
}

async fn delete_remote(client: &Client, auth: &Auth, url: &str) -> Result<(), CalDavError> {
    let response = client
        .request(method("DELETE"), url)
        .basic_auth(&auth.username, Some(&auth.password))
        .send()
        .await
        .map_err(|error| CalDavError::Upstream(format!("CalDAV delete failed: {error}")))?;
    let status = response.status();
    if status.is_success()
        || status == reqwest::StatusCode::NOT_FOUND
        || status == reqwest::StatusCode::GONE
    {
        return Ok(());
    }
    let text = response.text().await.unwrap_or_default();
    Err(status_error(status, &text))
}

fn now_timestamp() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn etag_conflict(local: Option<&str>, remote: Option<&str>) -> bool {
    matches!((local, remote), (Some(a), Some(b)) if a != b)
}

fn resource_url(collection_url: &str, filename: &str) -> Result<String, CalDavError> {
    let base = Url::parse(collection_url)
        .map_err(|error| CalDavError::BadRequest(format!("Invalid collection URL: {error}")))?;
    base.join(filename)
        .map(|url| url.to_string())
        .map_err(|error| CalDavError::BadRequest(format!("Invalid resource URL: {error}")))
}

fn depth_for_task(task: &Task, map: &HashMap<i64, Task>) -> usize {
    let mut depth = 0;
    let mut cursor = task.parent_id;
    let mut guard = 0;
    while let Some(parent_id) = cursor {
        guard += 1;
        if guard > 64 {
            break;
        }
        let Some(parent) = map.get(&parent_id) else {
            break;
        };
        depth += 1;
        cursor = parent.parent_id;
    }
    depth
}

pub async fn sync_list(state: &AppState, list_id: i64) -> Result<ListSyncResult, CalDavError> {
    let (list, secret, collection) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let list = db::get_list(&conn, list_id)
            .map_err(|error| CalDavError::Internal(error.to_string()))?
            .ok_or_else(|| CalDavError::NotFound("List not found".into()))?;
        let account_id = list
            .caldav_account_id
            .ok_or_else(|| CalDavError::BadRequest("List is not a CalDAV list".into()))?;
        let collection = list
            .caldav_url
            .clone()
            .ok_or_else(|| CalDavError::BadRequest("List is not a CalDAV list".into()))?;
        let secret = db::get_account_secret(&conn, account_id)
            .map_err(|error| CalDavError::Internal(error.to_string()))?
            .ok_or_else(|| CalDavError::NotFound("CalDAV account not found".into()))?;
        (list, secret, collection)
    };
    let auth = Auth::from_secret(&secret);
    let client = build_client(secret.account.allow_insecure)?;
    let collection = if collection.ends_with('/') {
        collection
    } else {
        format!("{collection}/")
    };

    let remote_items = match fetch_remote_todos(&client, &auth, &collection).await {
        Ok(items) => items,
        Err(error) => {
            set_error(state, list_id, Some(&error.message()));
            return Err(error);
        }
    };
    let remote_by_href: HashMap<String, RemoteTodo> = remote_items
        .iter()
        .map(|item| (item.href.clone(), item.clone()))
        .collect();

    let mut stats = ListSyncResult::default();
    let mut errors: Vec<String> = Vec::new();
    let mut removed_hrefs: HashSet<String> = HashSet::new();

    // Deletions requested locally.
    let (tombstones, local_tasks) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let _ = db::purge_remote_deleted_tombstones(&conn, list_id);
        let all = db::tasks_for_list_including_deleted(&conn, list_id)
            .map_err(|error| CalDavError::Internal(error.to_string()))?;
        let tombstones: Vec<Task> = all.iter().filter(|task| task.deleted).cloned().collect();
        let active: Vec<Task> = all.into_iter().filter(|task| !task.deleted).collect();
        (tombstones, active)
    };

    for task in tombstones {
        let Some(href) = task.caldav_href.clone() else {
            continue;
        };
        match delete_remote(&client, &auth, &href).await {
            Ok(()) => {
                let conn = state
                    .db
                    .lock()
                    .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
                db::clear_task_remote_link(&conn, task.id)
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                db::purge_remote_deleted_tombstones(&conn, list_id)
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                removed_hrefs.insert(href);
                stats.deleted += 1;
            }
            Err(error) => {
                if matches!(error, CalDavError::Unauthorized(_)) {
                    set_error(state, list_id, Some(&error.message()));
                    return Err(error);
                }
                errors.push(format!("Could not delete \"{}\" remotely: {}", task.title, error.message()));
            }
        }
    }

    // Push local changes to the server.
    let last_synced = list.last_synced_at.clone();
    let mut local_map: HashMap<i64, Task> = local_tasks
        .iter()
        .map(|task| (task.id, task.clone()))
        .collect();
    let (tag_names, place_names) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let tags: HashMap<i64, String> = db::all_tags(&conn)
            .map_err(|error| CalDavError::Internal(error.to_string()))?
            .into_iter()
            .map(|tag| (tag.id, tag.name))
            .collect();
        let places: HashMap<i64, String> = db::all_places(&conn)
            .map_err(|error| CalDavError::Internal(error.to_string()))?
            .into_iter()
            .map(|place| (place.id, place.name))
            .collect();
        (tags, places)
    };

    let mut order: Vec<i64> = local_tasks.iter().map(|task| task.id).collect();
    order.sort_by_key(|id| {
        let task = &local_map[id];
        (depth_for_task(task, &local_map), task.id)
    });

    let mut pushed_hrefs: HashSet<String> = HashSet::new();
    for id in order {
        let task = match local_map.get(&id).cloned() {
            Some(task) => task,
            None => continue,
        };
        let needs_push = task.caldav_href.is_none() || task.sync_dirty || last_synced.is_none();
        if !needs_push {
            continue;
        }
        let parent_uid = task
            .parent_id
            .and_then(|parent_id| local_map.get(&parent_id))
            .and_then(|parent| parent.caldav_uid.clone());
        let names: Vec<String> = task
            .tags
            .iter()
            .filter_map(|tag_id| tag_names.get(tag_id).cloned())
            .collect();
        let place_name = task
            .place_id
            .and_then(|place_id| place_names.get(&place_id).cloned());
        let timestamp = chrono::Utc::now().timestamp_millis();
        let existing_href = task.caldav_href.clone();
        let uid = task
            .caldav_uid
            .clone()
            .unwrap_or_else(|| format!("tasks-rs-{}-{}@tasks-rs.local", task.id, timestamp));
        let ics = build_vtodo(
            &task,
            &uid,
            parent_uid.as_deref(),
            &names,
            place_name.as_deref(),
        );

        if let Some(href) = existing_href {
            let remote = remote_by_href.get(&href);
            if let Some(remote) = remote {
                if etag_conflict(task.caldav_etag.as_deref(), remote.etag.as_deref()) {
                    errors.push(format!(
                        "Conflict on \"{}\": the server has a newer version.",
                        task.title
                    ));
                    continue;
                }
                match put_todo(&client, &auth, &href, &ics, remote.etag.as_deref(), false).await {
                    Ok(PutOutcome::Ok(etag)) => {
                        let conn = state
                            .db
                            .lock()
                            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
                        db::update_task_caldav_meta(&conn, id, Some(&uid), None, etag.as_deref())
                            .map_err(|error| CalDavError::Internal(error.to_string()))?;
                        if let Some(entry) = local_map.get_mut(&id) {
                            entry.caldav_uid = Some(uid);
                            entry.caldav_etag = etag;
                        }
                        pushed_hrefs.insert(href);
                        stats.updated += 1;
                    }
                    Ok(PutOutcome::NotFound) | Ok(PutOutcome::Conflict) => {
                        errors.push(format!(
                            "Conflict on \"{}\": the server has a newer version.",
                            task.title
                        ));
                    }
                    Ok(PutOutcome::Failed(message)) => errors.push(format!("\"{}\": {message}", task.title)),
                    Err(error) => {
                        if matches!(error, CalDavError::Unauthorized(_)) {
                            set_error(state, list_id, Some(&error.message()));
                            return Err(error);
                        }
                        errors.push(format!("\"{}\": {}", task.title, error.message()));
                    }
                }
                continue;
            }
            // The resource disappeared remotely; recreate it.
            let filename = format!("tasks-rs-{}-{}.ics", task.id, timestamp);
            let new_href = match resource_url(&collection, &filename) {
                Ok(url) => url,
                Err(error) => {
                    errors.push(error.message());
                    continue;
                }
            };
            match put_todo(&client, &auth, &new_href, &ics, None, true).await {
                Ok(PutOutcome::Ok(etag)) => {
                    let conn = state
                        .db
                        .lock()
                        .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
                    db::update_task_caldav_meta(
                        &conn,
                        id,
                        Some(&uid),
                        Some(&new_href),
                        etag.as_deref(),
                    )
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                    if let Some(entry) = local_map.get_mut(&id) {
                        entry.caldav_uid = Some(uid);
                        entry.caldav_href = Some(new_href.clone());
                        entry.caldav_etag = etag;
                    }
                    pushed_hrefs.insert(new_href);
                    stats.created += 1;
                }
                Ok(PutOutcome::Conflict) => errors.push(format!(
                    "Conflict on \"{}\": the server has a newer version.",
                    task.title
                )),
                Ok(PutOutcome::NotFound) => errors.push(format!("Could not upload \"{}\"", task.title)),
                Ok(PutOutcome::Failed(message)) => errors.push(format!("\"{}\": {message}", task.title)),
                Err(error) => errors.push(format!("\"{}\": {}", task.title, error.message())),
            }
        } else {
            let filename = format!("tasks-rs-{}-{}.ics", task.id, timestamp);
            let href = match resource_url(&collection, &filename) {
                Ok(url) => url,
                Err(error) => {
                    errors.push(error.message());
                    continue;
                }
            };
            match put_todo(&client, &auth, &href, &ics, None, true).await {
                Ok(PutOutcome::Ok(etag)) => {
                    let conn = state
                        .db
                        .lock()
                        .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
                    db::update_task_caldav_meta(&conn, id, Some(&uid), Some(&href), etag.as_deref())
                        .map_err(|error| CalDavError::Internal(error.to_string()))?;
                    if let Some(entry) = local_map.get_mut(&id) {
                        entry.caldav_uid = Some(uid);
                        entry.caldav_href = Some(href.clone());
                        entry.caldav_etag = etag;
                    }
                    pushed_hrefs.insert(href);
                    stats.created += 1;
                }
                Ok(PutOutcome::Conflict) => errors.push(format!(
                    "Conflict on \"{}\": the resource already exists on the server.",
                    task.title
                )),
                Ok(PutOutcome::NotFound) => errors.push(format!("Could not upload \"{}\"", task.title)),
                Ok(PutOutcome::Failed(message)) => errors.push(format!("\"{}\": {message}", task.title)),
                Err(error) => errors.push(format!("\"{}\": {}", task.title, error.message())),
            }
        }
    }

    // Pull remote changes and deletions.
    let pull = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let current = db::tasks_for_list_including_deleted(&conn, list_id)
            .map_err(|error| CalDavError::Internal(error.to_string()))?;
        let mut pull_created = 0usize;
        let mut pull_updated = 0usize;
        let mut pull_deleted = 0usize;

        for task in current.iter().filter(|task| !task.deleted) {
            if let Some(href) = &task.caldav_href {
                if !pushed_hrefs.contains(href) && !remote_by_href.contains_key(href) {
                    db::hard_delete_task_row(&conn, task.id)
                        .map_err(|error| CalDavError::Internal(error.to_string()))?;
                    pull_deleted += 1;
                }
            }
        }

        let mut uid_to_id: HashMap<String, i64> = HashMap::new();
        let mut parent_updates: Vec<(i64, Option<String>)> = Vec::new();
        for remote in &remote_items {
            if removed_hrefs.contains(&remote.href) {
                continue;
            }
            if pushed_hrefs.contains(&remote.href) {
                if let Ok(Some(id)) = db::find_task_id_by_uid(&conn, list_id, &remote.uid) {
                    uid_to_id.insert(remote.uid.clone(), id);
                }
                continue;
            }
            let existing = db::find_task_by_href(&conn, list_id, &remote.href)
                .map_err(|error| CalDavError::Internal(error.to_string()))?;
            if let Some(task) = existing {
                if task.deleted {
                    continue;
                }
                if task.caldav_etag == remote.etag {
                    uid_to_id.insert(remote.uid.clone(), task.id);
                    continue;
                }
                let id = db::apply_remote_todo(&conn, list_id, remote)
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                uid_to_id.insert(remote.uid.clone(), id);
                parent_updates.push((id, remote.parent_uid.clone()));
                pull_updated += 1;
            } else {
                let id = db::apply_remote_todo(&conn, list_id, remote)
                    .map_err(|error| CalDavError::Internal(error.to_string()))?;
                uid_to_id.insert(remote.uid.clone(), id);
                parent_updates.push((id, remote.parent_uid.clone()));
                pull_created += 1;
            }
        }
        for (id, parent_uid) in parent_updates {
            let parent_id = match parent_uid {
                Some(uid) => match uid_to_id.get(&uid).copied() {
                    Some(parent_id) => Some(parent_id),
                    None => db::find_task_id_by_uid(&conn, list_id, &uid)
                        .map_err(|error| CalDavError::Internal(error.to_string()))?,
                },
                None => None,
            };
            let parent_id = parent_id.filter(|parent_id| *parent_id != id);
            db::set_task_parent(&conn, id, parent_id)
                .map_err(|error| CalDavError::Internal(error.to_string()))?;
        }

        let all_errors_empty = errors.is_empty();
        if all_errors_empty {
            db::set_list_synced(&conn, list_id, &now_timestamp())
                .map_err(|error| CalDavError::Internal(error.to_string()))?;
        } else {
            db::set_list_sync_error(&conn, list_id, Some(&errors.join("; ")))
                .map_err(|error| CalDavError::Internal(error.to_string()))?;
        }
        (pull_created, pull_updated, pull_deleted)
    };

    stats.created += pull.0;
    stats.updated += pull.1;
    stats.deleted += pull.2;
    stats.errors = errors;
    Ok(stats)
}

fn set_error(state: &AppState, list_id: i64, message: Option<&str>) {
    if let Ok(conn) = state.db.lock() {
        let _ = db::set_list_sync_error(&conn, list_id, message);
    }
}

pub async fn sync_all_lists(state: &AppState) -> SyncStats {
    let list_ids: Vec<i64> = {
        let Ok(conn) = state.db.lock() else {
            return SyncStats {
                errors: vec!["Database lock poisoned".into()],
                ..Default::default()
            };
        };
        db::all_lists(&conn)
            .unwrap_or_default()
            .into_iter()
            .filter(|list| list.caldav_url.is_some())
            .map(|list| list.id)
            .collect()
    };
    let mut stats = SyncStats {
        lists: list_ids.len(),
        ..Default::default()
    };
    for list_id in list_ids {
        match sync_list(state, list_id).await {
            Ok(result) => {
                stats.synced += 1;
                stats.created += result.created;
                stats.updated += result.updated;
                stats.deleted += result.deleted;
                if !result.errors.is_empty() {
                    stats.failed += 1;
                    for error in result.errors {
                        stats.errors.push(format!("List {list_id}: {error}"));
                    }
                }
            }
            Err(error) => {
                stats.failed += 1;
                stats.errors.push(format!("List {list_id}: {}", error.message()));
            }
        }
    }
    stats
}

pub async fn connect_account(
    state: &AppState,
    input: CalDavAccountInput,
) -> Result<ConnectedAccount, CalDavError> {
    let server_url = input.server_url.unwrap_or_default().trim().to_string();
    if server_url.is_empty() {
        return Err(CalDavError::BadRequest("Server URL is required".into()));
    }
    let base = Url::parse(&server_url)
        .map_err(|error| CalDavError::BadRequest(format!("Invalid server URL: {error}")))?;
    let username = input.username.unwrap_or_default().trim().to_string();
    if username.is_empty() {
        return Err(CalDavError::BadRequest("Username is required".into()));
    }
    let password = input.password.unwrap_or_default();
    let allow_insecure = input.allow_insecure.unwrap_or(false);
    let name = input
        .name
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            let host = base.host_str().unwrap_or("CalDAV");
            format!("CalDAV ({host})")
        });

    let temp_secret = CalDavAccountSecret {
        account: CalDavAccount {
            id: 0,
            name: name.clone(),
            server_url: server_url.clone(),
            username: username.clone(),
            allow_insecure,
        },
        password: password.clone(),
    };
    let client = build_client(allow_insecure)?;
    let calendars = discover_calendars(&client, &Auth::from_secret(&temp_secret)).await?;

    let (account, lists) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let account = db::create_account(
            &conn,
            &name,
            &server_url,
            &username,
            &password,
            allow_insecure,
        )
        .map_err(|error| CalDavError::Internal(error.to_string()))?;
        let mut lists = Vec::new();
        for calendar in &calendars {
            let list = db::create_caldav_list(
                &conn,
                account.id,
                &calendar.name,
                &calendar.color,
                "cloud",
                &calendar.url,
            )
            .map_err(|error| CalDavError::Internal(error.to_string()))?;
            lists.push(list);
        }
        (account, lists)
    };

    let mut sync = SyncStats {
        lists: lists.len(),
        ..Default::default()
    };
    for list in &lists {
        match sync_list(state, list.id).await {
            Ok(result) => {
                sync.synced += 1;
                sync.created += result.created;
                sync.updated += result.updated;
                sync.deleted += result.deleted;
                if !result.errors.is_empty() {
                    sync.failed += 1;
                    for error in result.errors {
                        sync.errors.push(format!("{}: {error}", list.name));
                    }
                }
            }
            Err(error) => {
                sync.failed += 1;
                sync.errors.push(format!("{}: {}", list.name, error.message()));
            }
        }
    }

    let refreshed_lists = {
        let conn = state
            .db
            .lock()
            .map_err(|_| CalDavError::Internal("database lock poisoned".into()))?;
        let mut refreshed = Vec::new();
        for list in lists {
            if let Ok(Some(fresh)) = db::get_list(&conn, list.id) {
                refreshed.push(fresh);
            }
        }
        refreshed
    };

    Ok(ConnectedAccount {
        account,
        lists: refreshed_lists,
        sync,
    })
}
