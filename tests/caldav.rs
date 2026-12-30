use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::response::Response;
use axum::routing::any;
use axum::Router;
use serde_json::{json, Value};
use tasks_rs::{app, db, AppState};
use tower::ServiceExt;

const COLLECTION_PATH: &str = "/calendars/alice/tasks/";
const AUTH_HEADER: &str = "Basic YWxpY2U6c2VjcmV0";

#[derive(Clone)]
struct MockItem {
    ics: String,
    etag: String,
}

#[derive(Default)]
struct MockData {
    items: HashMap<String, MockItem>,
    counter: u64,
    requests: Vec<String>,
}

#[derive(Clone)]
struct MockState {
    inner: Arc<Mutex<MockData>>,
    require_digest: bool,
    auth_header: Arc<Mutex<String>>,
}

impl MockState {
    fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(MockData::default())),
            require_digest: false,
            auth_header: Arc::new(Mutex::new(AUTH_HEADER.to_string())),
        }
    }

    fn new_digest() -> Self {
        Self {
            inner: Arc::new(Mutex::new(MockData::default())),
            require_digest: true,
            auth_header: Arc::new(Mutex::new(AUTH_HEADER.to_string())),
        }
    }

    fn set_auth_header(&self, value: &str) {
        *self.auth_header.lock().unwrap() = value.to_string();
    }

    fn add_item(&self, name: &str, ics: &str, etag: &str) {
        let mut data = self.inner.lock().unwrap();
        data.items.insert(
            name.to_string(),
            MockItem {
                ics: ics.to_string(),
                etag: etag.to_string(),
            },
        );
    }

    fn set_item(&self, name: &str, ics: &str, etag: &str) {
        self.add_item(name, ics, etag);
    }

    fn remove_item(&self, name: &str) {
        self.inner.lock().unwrap().items.remove(name);
    }

    fn item(&self, name: &str) -> Option<MockItem> {
        self.inner
            .lock()
            .unwrap()
            .items
            .get(name)
            .map(|item| MockItem {
                ics: item.ics.clone(),
                etag: item.etag.clone(),
            })
    }

    fn item_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .inner
            .lock()
            .unwrap()
            .items
            .keys()
            .cloned()
            .collect();
        names.sort();
        names
    }

    fn requests(&self) -> Vec<String> {
        self.inner.lock().unwrap().requests.clone()
    }
}

fn xml_response(status: StatusCode, body: String) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
        .body(Body::from(body))
        .unwrap()
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn mock_multistatus(inner: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<d:multistatus xmlns:d="DAV:" xmlns:cal="urn:ietf:params:xml:ns:caldav" xmlns:ical="http://apple.com/ns/ical/">{inner}</d:multistatus>"#
    )
}

async fn mock_handler(State(state): State<MockState>, request: Request<Body>) -> Response {
    let method = request.method().as_str().to_string();
    let path = request.uri().path().to_string();
    let headers: HeaderMap = request.headers().clone();
    let body = axum::body::to_bytes(request.into_body(), usize::MAX)
        .await
        .unwrap_or_default();

    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if state.require_digest {
        let accepted = auth.starts_with("Digest ")
            && auth.contains("username=\"alice\"")
            && auth.contains("realm=\"TestDAV\"")
            && auth.contains("nonce=\"simplenonce\"")
            && auth.contains("opaque=\"simpleopaque\"")
            && auth.contains("qop=auth")
            && auth.contains("response=\"");
        if !accepted {
            return Response::builder()
                .status(StatusCode::UNAUTHORIZED)
                .header(
                    header::WWW_AUTHENTICATE,
                    "Digest realm=\"TestDAV\", qop=\"auth\", nonce=\"simplenonce\", opaque=\"simpleopaque\"",
                )
                .body(Body::empty())
                .unwrap();
        }
    } else if auth != state.auth_header.lock().unwrap().as_str() {
        return Response::builder()
            .status(StatusCode::UNAUTHORIZED)
            .header(header::WWW_AUTHENTICATE, "Basic realm=\"CalDAV\"")
            .body(Body::empty())
            .unwrap();
    }

    {
        let mut data = state.inner.lock().unwrap();
        data.requests.push(format!("{method} {path}"));
    }

    match method.as_str() {
        "PROPFIND" => match path.as_str() {
            "/" => {
                let body = mock_multistatus(
                    r#"<d:response><d:href>/</d:href><d:propstat><d:prop><d:current-user-principal><d:href>/principals/alice/</d:href></d:current-user-principal></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"#,
                );
                xml_response(StatusCode::MULTI_STATUS, body)
            }
            "/principals/alice/" => {
                let body = mock_multistatus(
                    r#"<d:response><d:href>/principals/alice/</d:href><d:propstat><d:prop><cal:calendar-home-set><d:href>/calendars/alice/</d:href></cal:calendar-home-set></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"#,
                );
                xml_response(StatusCode::MULTI_STATUS, body)
            }
            "/calendars/alice/" => {
                let body = mock_multistatus(
                    r#"<d:response><d:href>/calendars/alice/tasks/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/><cal:calendar/></d:resourcetype><d:displayname>Reminders</d:displayname><ical:calendar-color>#00AA00FF</ical:calendar-color><cal:supported-calendar-component-set><cal:comp name="VTODO"/></cal:supported-calendar-component-set></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"#,
                );
                xml_response(StatusCode::MULTI_STATUS, body)
            }
            _ => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Body::empty())
                .unwrap(),
        },
        "REPORT" if path == COLLECTION_PATH => {
            let data = state.inner.lock().unwrap();
            let mut responses = String::new();
            for (name, item) in &data.items {
                responses.push_str(&format!(
                    r#"<d:response><d:href>{}{}</d:href><d:propstat><d:prop><d:getetag>{}</d:getetag><cal:calendar-data>{}</cal:calendar-data></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"#,
                    COLLECTION_PATH,
                    name,
                    xml_escape(&item.etag),
                    xml_escape(&item.ics),
                ));
            }
            xml_response(StatusCode::MULTI_STATUS, mock_multistatus(&responses))
        }
        "PUT" if path.starts_with(COLLECTION_PATH) => {
            let name = path.trim_start_matches(COLLECTION_PATH).to_string();
            let if_none_match = headers
                .get("if-none-match")
                .and_then(|value| value.to_str().ok());
            let if_match = headers
                .get("if-match")
                .and_then(|value| value.to_str().ok());
            let mut data = state.inner.lock().unwrap();
            let existing = data.items.get(&name).cloned();
            if if_none_match == Some("*") && existing.is_some() {
                return Response::builder()
                    .status(StatusCode::PRECONDITION_FAILED)
                    .body(Body::empty())
                    .unwrap();
            }
            if let Some(expected) = if_match {
                match &existing {
                    Some(item) if item.etag == expected => {}
                    _ => {
                        return Response::builder()
                            .status(StatusCode::PRECONDITION_FAILED)
                            .body(Body::empty())
                            .unwrap();
                    }
                }
            }
            let created = existing.is_none();
            data.counter += 1;
            let etag = format!("\"etag-{}\"", data.counter);
            data.items.insert(
                name,
                MockItem {
                    ics: String::from_utf8_lossy(&body).into_owned(),
                    etag: etag.clone(),
                },
            );
            Response::builder()
                .status(if created {
                    StatusCode::CREATED
                } else {
                    StatusCode::NO_CONTENT
                })
                .header(header::ETAG, etag)
                .body(Body::empty())
                .unwrap()
        }
        "DELETE" if path.starts_with(COLLECTION_PATH) => {
            let name = path.trim_start_matches(COLLECTION_PATH);
            let removed = state.inner.lock().unwrap().items.remove(name);
            Response::builder()
                .status(if removed.is_some() {
                    StatusCode::NO_CONTENT
                } else {
                    StatusCode::NOT_FOUND
                })
                .body(Body::empty())
                .unwrap()
        }
        _ => Response::builder()
            .status(StatusCode::METHOD_NOT_ALLOWED)
            .body(Body::empty())
            .unwrap(),
    }
}

async fn spawn_mock(state: MockState) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = Router::new()
        .fallback(any(mock_handler))
        .with_state(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    format!("http://{addr}/")
}

async fn send(
    router: &Router,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, String) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(value) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(builder.body(body).expect("request"))
        .await
        .expect("response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

fn parse(body: &str) -> Value {
    serde_json::from_str(body).expect("json")
}

fn remote_ics(uid: &str, title: &str) -> String {
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:{uid}\r\nSUMMARY:{title}\r\nDESCRIPTION:From the server\r\nDUE;VALUE=DATE:20300105\r\nPRIORITY:5\r\nSTATUS:NEEDS-ACTION\r\nCATEGORIES:Shopping\r\nLOCATION:Corner Store\r\nEND:VTODO\r\nEND:VCALENDAR\r\n"
    )
}

#[tokio::test]
async fn caldav_connect_pull_push_and_delete_round_trip() {
    let mock = MockState::new();
    mock.add_item("remote-1.ics", &remote_ics("remote-1", "Buy milk"), "\"etag-1\"");
    let server_url = spawn_mock(mock.clone()).await;

    let state = AppState::in_memory().expect("app state");
    let router = app(state.clone());

    // Wrong password is rejected cleanly.
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/caldav/accounts",
        Some(json!({
            "name": "Bad",
            "server_url": server_url,
            "username": "alice",
            "password": "wrong"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert!(body.contains("authentication failed"), "{body}");
    {
        let conn = state.db.lock().unwrap();
        assert!(db::all_accounts(&conn).unwrap().is_empty());
    }

    // Connect with valid credentials, discover the calendar, and pull the VTODO.
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/caldav/accounts",
        Some(json!({
            "name": "Test CalDAV",
            "server_url": server_url,
            "username": "alice",
            "password": "secret"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let connected = parse(&body);
    let account_id = connected["account"]["id"].as_i64().expect("account id");
    assert_eq!(connected["account"]["name"], "Test CalDAV");
    assert!(connected["account"].get("password").is_none());
    assert_eq!(connected["lists"].as_array().unwrap().len(), 1);
    assert_eq!(connected["lists"][0]["name"], "Reminders");
    assert_eq!(connected["lists"][0]["color"], "#00AA00");
    assert_eq!(connected["sync"]["created"], 1);
    assert_eq!(connected["sync"]["errors"].as_array().unwrap().len(), 0);
    let list_id = connected["lists"][0]["id"].as_i64().expect("list id");
    let mock_requests = mock.requests();
    assert!(mock_requests.iter().any(|r| r.starts_with("PROPFIND /")));
    assert!(mock_requests
        .iter()
        .any(|r| r.starts_with(&format!("REPORT {COLLECTION_PATH}"))));

    let (_, page) = send(&router, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(page.contains("Reminders"));
    assert!(page.contains("Buy milk"));
    assert!(page.contains("Corner Store"));
    assert!(page.contains("Shopping"));

    let (task_id, place_id, tag_id) = {
        let conn = state.db.lock().unwrap();
        let tasks = db::all_tasks(&conn).unwrap();
        let task = tasks
            .iter()
            .find(|task| task.title == "Buy milk")
            .expect("imported task");
        assert_eq!(task.caldav_uid.as_deref(), Some("remote-1"));
        assert_eq!(task.caldav_etag.as_deref(), Some("\"etag-1\""));
        assert!(task
            .caldav_href
            .as_deref()
            .unwrap()
            .ends_with("/calendars/alice/tasks/remote-1.ics"));
        assert_eq!(task.priority, 2);
        assert_eq!(task.due_date.as_deref(), Some("2030-01-05"));
        (
            task.id,
            task.place_id.expect("resolved place"),
            task.tags[0],
        )
    };

    // Local edit is pushed to the server on the next sync.
    let update = json!({
        "list_id": list_id,
        "title": "Buy oat milk",
        "notes": "Updated on client",
        "due_date": "2030-01-06",
        "due_time": "09:30",
        "start_date": null,
        "priority": 3,
        "completed": false,
        "recurrence": "weekly",
        "place_id": place_id,
        "reminders": [],
        "tags": [tag_id],
        "subtasks": []
    });
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/tasks/{task_id}"),
        Some(update),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["lists"], 1);
    assert_eq!(stats["synced"], 1);
    assert_eq!(stats["updated"], 1);
    assert_eq!(stats["errors"].as_array().unwrap().len(), 0, "{body}");

    let pushed = mock.item("remote-1.ics").expect("pushed item");
    assert!(pushed.ics.contains("SUMMARY:Buy oat milk"), "{}", pushed.ics);
    assert!(pushed.ics.contains("PRIORITY:1"), "{}", pushed.ics);
    assert!(pushed.ics.contains("RRULE:FREQ=WEEKLY"), "{}", pushed.ics);
    assert!(pushed.ics.contains("LOCATION:Corner Store"), "{}", pushed.ics);
    assert!(pushed.ics.contains("CATEGORIES:Shopping"), "{}", pushed.ics);
    assert!(pushed.ics.contains("UID:remote-1"), "{}", pushed.ics);

    // A remote edit is pulled and overwrites the local copy.
    mock.set_item(
        "remote-1.ics",
        &remote_ics("remote-1", "Buy almond milk"),
        "\"etag-remote-2\"",
    );
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["updated"], 1, "{body}");
    let (_, page) = send(&router, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(page.contains("Buy almond milk"));
    assert!(!page.contains("Buy oat milk"));

    // A new local task is created on the server.
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(json!({
            "list_id": list_id,
            "title": "Email landlord",
            "notes": "",
            "due_date": null,
            "due_time": null,
            "start_date": null,
            "priority": 0,
            "completed": false,
            "recurrence": null,
            "place_id": null,
            "reminders": [],
            "tags": [],
            "subtasks": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let new_task_id = parse(&body)["id"].as_i64().expect("new task id");
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["created"], 1, "{body}");
    let names = mock.item_names();
    assert_eq!(names.len(), 2, "{names:?}");
    let created_name = names
        .iter()
        .find(|name| *name != "remote-1.ics")
        .expect("created resource");
    let created_item = mock.item(created_name).unwrap();
    assert!(created_item.ics.contains("SUMMARY:Email landlord"));
    assert!(created_item.ics.contains("UID:tasks-rs-"));
    let (_, page) = send(&router, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(page.contains("Email landlord"));

    // A local delete removes the remote resource on the next sync.
    let (status, _) = send(
        &router,
        Method::DELETE,
        &format!("/api/tasks/{new_task_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["deleted"], 1, "{body}");
    assert_eq!(mock.item_names(), vec!["remote-1.ics".to_string()]);
    assert!(mock
        .requests()
        .iter()
        .any(|request| request.starts_with(&format!("DELETE {COLLECTION_PATH}"))));

    mock.remove_item("remote-1.ics");
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["deleted"], 1, "{body}");
    let (_, page) = send(&router, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(page.contains("No tasks"));
    {
        let conn = state.db.lock().unwrap();
        assert!(db::tasks_for_list_including_deleted(&conn, list_id)
            .unwrap()
            .is_empty());
    }

    // Removing the account removes its local lists and tasks.
    let (status, _) = send(
        &router,
        Method::DELETE,
        &format!("/api/caldav/accounts/{account_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    {
        let conn = state.db.lock().unwrap();
        assert!(db::all_accounts(&conn).unwrap().is_empty());
        assert!(db::all_lists(&conn)
            .unwrap()
            .iter()
            .all(|list| list.caldav_account_id.is_none()));
    }
    let (_, page) = send(&router, Method::GET, "/", None).await;
    assert!(page.contains("My Tasks"));
}

#[tokio::test]
async fn caldav_settings_modal_lists_accounts_after_connect() {
    let mock = MockState::new();
    let server_url = spawn_mock(mock.clone()).await;
    let state = AppState::in_memory().expect("app state");
    let router = app(state);
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/caldav/accounts",
        Some(json!({
            "server_url": server_url,
            "username": "alice",
            "password": "secret",
            "allow_insecure": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (_, home) = send(&router, Method::GET, "/?view=list-1&settings=home", None).await;
    assert!(home.contains("settings-screen"));
    assert!(home.contains("Add account"));
    assert!(home.contains("Look and feel"));
    assert!(home.contains("Synchronization"));
    let (_, page) = send(&router, Method::GET, "/?view=list-1&settings=sync", None).await;
    assert!(page.contains("Synchronization"));
    assert!(page.contains("Add CalDAV account"));
    assert!(page.contains("sync-all"));
    assert!(page.contains("modal-caldav"));
    assert!(page.contains("data-account-interval"));
    assert!(page.contains("Manual only"));
}

#[tokio::test]
async fn caldav_account_fields_can_be_edited() {
    let mock = MockState::new();
    let server_url = spawn_mock(mock.clone()).await;
    let state = AppState::in_memory().expect("app state");
    let router = app(state.clone());

    let (status, body) = send(
        &router,
        Method::POST,
        "/api/caldav/accounts",
        Some(json!({
            "name": "Original",
            "server_url": server_url,
            "username": "alice",
            "password": "secret",
            "allow_insecure": false,
            "sync_interval_secs": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let connected = parse(&body);
    let account_id = connected["account"]["id"].as_i64().unwrap();
    let list_id = connected["lists"][0]["id"].as_i64().unwrap();

    // Interval-only updates keep existing behavior.
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/caldav/accounts/{account_id}"),
        Some(json!({ "sync_interval_secs": 60 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let account = parse(&body);
    assert_eq!(account["name"], "Original");
    assert_eq!(account["sync_interval_secs"], 60);

    // Rename, toggle certificate permission, change interval, and keep the stored password.
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/caldav/accounts/{account_id}"),
        Some(json!({
            "name": "Renamed",
            "server_url": server_url,
            "username": "alice",
            "password": "",
            "allow_insecure": true,
            "sync_interval_secs": 300
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let account = parse(&body);
    assert_eq!(account["name"], "Renamed");
    assert_eq!(account["server_url"], server_url);
    assert_eq!(account["username"], "alice");
    assert_eq!(account["allow_insecure"], true);
    assert_eq!(account["sync_interval_secs"], 300);
    assert!(account.get("password").is_none());
    {
        let conn = state.db.lock().unwrap();
        let secret = db::get_account_secret(&conn, account_id)
            .unwrap()
            .expect("account secret");
        assert_eq!(secret.password, "secret");
        assert_eq!(secret.account.name, "Renamed");
        assert!(secret.account.allow_insecure);
    }

    let (_, page) = send(&router, Method::GET, "/?view=list-1&settings=sync", None).await;
    assert!(page.contains("Renamed"));
    assert!(page.contains("data-action=\"edit-account\""));
    assert!(page.contains("id=\"caldav-modal-title\""));

    // Wrong credentials are rejected during validation and leave the account unchanged.
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/caldav/accounts/{account_id}"),
        Some(json!({
            "name": "Should not save",
            "server_url": server_url,
            "username": "alice",
            "password": "wrong",
            "allow_insecure": true,
            "sync_interval_secs": 300
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert!(body.contains("authentication failed"), "{body}");
    {
        let conn = state.db.lock().unwrap();
        let secret = db::get_account_secret(&conn, account_id)
            .unwrap()
            .expect("account secret");
        assert_eq!(secret.account.name, "Renamed");
        assert_eq!(secret.password, "secret");
    }

    // Empty username is rejected.
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/caldav/accounts/{account_id}"),
        Some(json!({
            "server_url": server_url,
            "username": "   "
        })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(body.contains("Username is required"), "{body}");

    // Change the password. The mock server now expects "alice:secret2".
    mock.set_auth_header("Basic YWxpY2U6c2VjcmV0Mg==");
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/caldav/accounts/{account_id}"),
        Some(json!({
            "name": "Renamed",
            "server_url": server_url,
            "username": "alice",
            "password": "secret2",
            "allow_insecure": true,
            "sync_interval_secs": 300
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    {
        let conn = state.db.lock().unwrap();
        let secret = db::get_account_secret(&conn, account_id)
            .unwrap()
            .expect("account secret");
        assert_eq!(secret.password, "secret2");
    }

    // Move the account to another server; the existing list follows the discovered calendar.
    let mock2 = MockState::new();
    mock2.set_auth_header("Basic YWxpY2U6c2VjcmV0Mg==");
    mock2.add_item(
        "remote-2.ics",
        &remote_ics("remote-2", "From new server"),
        "\"etag-2\"",
    );
    let server_url2 = spawn_mock(mock2.clone()).await;
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/caldav/accounts/{account_id}"),
        Some(json!({
            "name": "Renamed",
            "server_url": server_url2,
            "username": "alice",
            "password": "secret2",
            "allow_insecure": true,
            "sync_interval_secs": 300
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(parse(&body)["server_url"], server_url2);
    {
        let conn = state.db.lock().unwrap();
        let list = db::get_list(&conn, list_id).unwrap().expect("list");
        assert_eq!(
            list.caldav_url.as_deref(),
            Some(format!("{}{}", server_url2.trim_end_matches('/'), COLLECTION_PATH).as_str())
        );
    }

    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["errors"].as_array().unwrap().len(), 0, "{body}");
    {
        let conn = state.db.lock().unwrap();
        assert!(db::tasks_for_list_including_deleted(&conn, list_id)
            .unwrap()
            .iter()
            .any(|task| task.title == "From new server"));
    }
}

fn linked_ics(uid: &str, title: &str, parent_uid: Option<&str>) -> String {
    let related = parent_uid
        .map(|parent| format!("RELATED-TO;RELTYPE=PARENT:{parent}\r\n"))
        .unwrap_or_default();
    format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:{uid}\r\nSUMMARY:{title}\r\n{related}STATUS:NEEDS-ACTION\r\nEND:VTODO\r\nEND:VCALENDAR\r\n"
    )
}

#[tokio::test]
async fn caldav_syncs_subtasks_through_related_to_and_deletes_subtrees() {
    let mock = MockState::new();
    mock.add_item(
        "parent.ics",
        &linked_ics("parent-1", "Parent task", None),
        "\"etag-p1\"",
    );
    mock.add_item(
        "child.ics",
        &linked_ics("child-1", "Child task", Some("parent-1")),
        "\"etag-c1\"",
    );
    let server_url = spawn_mock(mock.clone()).await;
    let state = AppState::in_memory().expect("app state");
    let router = app(state.clone());
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/caldav/accounts",
        Some(json!({
            "server_url": server_url,
            "username": "alice",
            "password": "secret"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let connected = parse(&body);
    assert_eq!(connected["sync"]["created"], 2);
    let list_id = connected["lists"][0]["id"].as_i64().unwrap();

    let (parent_id, child_id, child_tags) = {
        let conn = state.db.lock().unwrap();
        let tasks = db::all_tasks(&conn).unwrap();
        let parent = tasks.iter().find(|task| task.title == "Parent task").unwrap();
        let child = tasks.iter().find(|task| task.title == "Child task").unwrap();
        assert_eq!(parent.parent_id, None);
        assert_eq!(child.parent_id, Some(parent.id));
        assert_eq!(child.caldav_uid.as_deref(), Some("child-1"));
        (parent.id, child.id, child.tags.clone())
    };
    let (_, page) = send(&router, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(page.contains("Parent task"));
    assert!(page.contains("Child task"));

    // Editing a synced subtask keeps its RELATED-TO parent link.
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/tasks/{child_id}"),
        Some(json!({
            "list_id": list_id,
            "title": "Child edited",
            "notes": "",
            "due_date": null,
            "due_time": null,
            "start_date": null,
            "priority": 0,
            "completed": false,
            "recurrence": null,
            "place_id": null,
            "reminders": [],
            "tags": child_tags,
            "subtasks": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["errors"].as_array().unwrap().len(), 0, "{body}");
    let child_item = mock.item("child.ics").expect("child item");
    assert!(child_item.ics.contains("SUMMARY:Child edited"));
    assert!(
        child_item
            .ics
            .contains("RELATED-TO;RELTYPE=PARENT:parent-1"),
        "{}",
        child_item.ics
    );

    // A new local subtask is pushed with a parent reference.
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(json!({
            "list_id": list_id,
            "parent_id": parent_id,
            "title": "Local subtask",
            "notes": "",
            "due_date": null,
            "due_time": null,
            "start_date": null,
            "priority": 0,
            "completed": false,
            "recurrence": null,
            "place_id": null,
            "reminders": [],
            "tags": [],
            "subtasks": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["created"], 1, "{body}");
    let names = mock.item_names();
    assert_eq!(names.len(), 3, "{names:?}");
    let new_name = names
        .iter()
        .find(|name| *name != "parent.ics" && *name != "child.ics")
        .unwrap();
    let new_item = mock.item(new_name).unwrap();
    assert!(new_item.ics.contains("SUMMARY:Local subtask"));
    assert!(
        new_item
            .ics
            .contains("RELATED-TO;RELTYPE=PARENT:parent-1"),
        "{}",
        new_item.ics
    );

    // Deleting the parent locally removes the parent and both children remotely.
    let (status, _) = send(
        &router,
        Method::DELETE,
        &format!("/api/tasks/{parent_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["deleted"], 3, "{body}");
    assert!(mock.item_names().is_empty());
    let (_, page) = send(&router, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(page.contains("No tasks"));
}

#[tokio::test]
async fn caldav_conflict_keeps_server_version_and_reports_it() {
    let mock = MockState::new();
    mock.add_item(
        "item.ics",
        &remote_ics("remote-conflict", "Original"),
        "\"etag-1\"",
    );
    let server_url = spawn_mock(mock.clone()).await;
    let state = AppState::in_memory().expect("app state");
    let router = app(state.clone());
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/caldav/accounts",
        Some(json!({
            "server_url": server_url,
            "username": "alice",
            "password": "secret"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let list_id = parse(&body)["lists"][0]["id"].as_i64().unwrap();

    let (task_id, place_id, tag_id) = {
        let conn = state.db.lock().unwrap();
        let task = db::all_tasks(&conn)
            .unwrap()
            .into_iter()
            .find(|task| task.title == "Original")
            .unwrap();
        (task.id, task.place_id.unwrap(), task.tags[0])
    };

    // Local edit marks the task as changed.
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/tasks/{task_id}"),
        Some(json!({
            "list_id": list_id,
            "title": "Local edit",
            "notes": "From the client",
            "due_date": "2030-01-05",
            "due_time": null,
            "start_date": null,
            "priority": 2,
            "completed": false,
            "recurrence": null,
            "place_id": place_id,
            "reminders": [],
            "tags": [tag_id],
            "subtasks": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // The server changed the same task in the meantime.
    mock.set_item(
        "item.ics",
        &remote_ics("remote-conflict", "Remote edit"),
        "\"etag-2\"",
    );
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["errors"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(stats["updated"], 1, "{body}");
    assert_eq!(stats["failed"], 1, "{body}");
    // The remote version won and was not overwritten by the local edit.
    assert!(mock
        .item("item.ics")
        .unwrap()
        .ics
        .contains("SUMMARY:Remote edit"));

    let (_, page) = send(&router, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(page.contains(">Remote edit<"));
    assert!(!page.contains(">Local edit<"));
    assert!(page.contains("drawer-sync-error"));

    // The next clean sync clears the list error.
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["errors"].as_array().unwrap().len(), 0, "{body}");
    let (_, page) = send(&router, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(!page.contains("drawer-sync-error"));
}

#[tokio::test]
async fn caldav_connects_to_digest_only_server() {
    let mock = MockState::new_digest();
    mock.add_item(
        "remote-1.ics",
        &remote_ics("remote-digest", "Digest task"),
        "\"etag-1\"",
    );
    let server_url = spawn_mock(mock.clone()).await;
    let state = AppState::in_memory().expect("app state");
    let router = app(state.clone());
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/caldav/accounts",
        Some(json!({
            "name": "Digest server",
            "server_url": server_url,
            "username": "alice",
            "password": "secret"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let connected = parse(&body);
    assert_eq!(connected["sync"]["created"], 1, "{body}");
    assert_eq!(connected["sync"]["errors"].as_array().unwrap().len(), 0);
    let list_id = connected["lists"][0]["id"].as_i64().unwrap();
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["errors"].as_array().unwrap().len(), 0, "{body}");

    let (_, page) = send(&router, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(page.contains("Digest task"));

    // A local edit also goes through Digest auth.
    let task_id = {
        let conn = state.db.lock().unwrap();
        db::all_tasks(&conn)
            .unwrap()
            .into_iter()
            .find(|task| task.title == "Digest task")
            .unwrap()
            .id
    };
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/tasks/{task_id}"),
        Some(json!({
            "list_id": list_id,
            "title": "Digest task edited",
            "notes": "",
            "due_date": null,
            "due_time": null,
            "start_date": null,
            "priority": 0,
            "completed": false,
            "recurrence": null,
            "place_id": null,
            "reminders": [],
            "tags": [],
            "subtasks": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = send(&router, Method::POST, "/api/caldav/sync", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let stats = parse(&body);
    assert_eq!(stats["errors"].as_array().unwrap().len(), 0, "{body}");
    assert!(mock
        .item("remote-1.ics")
        .unwrap()
        .ics
        .contains("SUMMARY:Digest task edited"));
}

async fn wait_until<F>(mut condition: F, timeout: std::time::Duration) -> bool
where
    F: FnMut() -> bool,
{
    let start = std::time::Instant::now();
    loop {
        if condition() {
            return true;
        }
        if start.elapsed() >= timeout {
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn caldav_auto_sync_pushes_changes_and_periodic_pull_imports_remote() {
    let mock = MockState::new();
    mock.add_item(
        "initial.ics",
        &remote_ics("initial", "Initial task"),
        "\"etag-initial\"",
    );
    let server_url = spawn_mock(mock.clone()).await;
    let state = AppState::in_memory().expect("app state");
    let router = app(state.clone());

    let (status, body) = send(
        &router,
        Method::POST,
        "/api/caldav/accounts",
        Some(json!({
            "server_url": server_url,
            "username": "alice",
            "password": "secret",
            "sync_interval_secs": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let connected = parse(&body);
    let list_id = connected["lists"][0]["id"].as_i64().unwrap();

    tasks_rs::sync::start_worker(
        &state,
        std::time::Duration::from_millis(50),
        std::time::Duration::from_millis(40),
    );

    // A new task is pushed without calling the sync endpoint.
    let (status, body) = send(
        &router,
        Method::POST,
        "/api/tasks",
        Some(json!({
            "list_id": list_id,
            "title": "Auto pushed",
            "notes": "",
            "due_date": null,
            "due_time": null,
            "start_date": null,
            "priority": 0,
            "completed": false,
            "recurrence": null,
            "place_id": null,
            "reminders": [],
            "tags": [],
            "subtasks": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let new_id = parse(&body)["id"].as_i64().unwrap();
    let mock_clone = mock.clone();
    assert!(
        wait_until(
            || mock_clone
                .item_names()
                .iter()
                .any(|name| mock_clone
                    .item(name)
                    .map(|item| item.ics.contains("SUMMARY:Auto pushed"))
                    .unwrap_or(false)),
            std::time::Duration::from_secs(3),
        )
        .await,
        "auto sync did not push the new task"
    );
    assert!(
        wait_until(
            || {
                let conn = state.db.lock().unwrap();
                db::all_tasks(&conn)
                    .unwrap()
                    .into_iter()
                    .find(|task| task.id == new_id)
                    .and_then(|task| task.caldav_href)
                    .is_some()
            },
            std::time::Duration::from_secs(3),
        )
        .await,
        "local task was not linked after auto sync"
    );

    // Local edits are pushed automatically as well.
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/tasks/{new_id}"),
        Some(json!({
            "list_id": list_id,
            "title": "Auto pushed edited",
            "notes": "",
            "due_date": null,
            "due_time": null,
            "start_date": null,
            "priority": 0,
            "completed": false,
            "recurrence": null,
            "place_id": null,
            "reminders": [],
            "tags": [],
            "subtasks": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mock_clone = mock.clone();
    assert!(
        wait_until(
            || mock_clone
                .item_names()
                .iter()
                .any(|name| mock_clone
                    .item(name)
                    .map(|item| item.ics.contains("SUMMARY:Auto pushed edited"))
                    .unwrap_or(false)),
            std::time::Duration::from_secs(3),
        )
        .await,
        "auto sync did not push the edit"
    );

    // Deletions are pushed automatically through the tombstone queue.
    let (status, _) = send(
        &router,
        Method::DELETE,
        &format!("/api/tasks/{new_id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let mock_clone = mock.clone();
    assert!(
        wait_until(
            || mock_clone.item_names() == vec!["initial.ics".to_string()],
            std::time::Duration::from_secs(3),
        )
        .await,
        "auto sync did not delete the remote resource"
    );

    // Periodic pull imports remote changes and bumps the revision.
    let revision_before = state.revision();
    mock.add_item(
        "periodic.ics",
        &remote_ics("periodic-1", "Periodic pulled"),
        "\"etag-periodic\"",
    );
    assert!(
        wait_until(
            || {
                let conn = state.db.lock().unwrap();
                db::all_tasks(&conn)
                    .unwrap()
                    .iter()
                    .any(|task| task.title == "Periodic pulled")
            },
            std::time::Duration::from_secs(3),
        )
        .await,
        "periodic pull did not import the remote task"
    );
    assert!(
        wait_until(
            || state.revision() > revision_before,
            std::time::Duration::from_secs(1),
        )
        .await,
        "revision did not increase after a remote change"
    );

    let (status, body) = send(&router, Method::GET, "/api/caldav/status", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let status_json = parse(&body);
    assert!(status_json["revision"].as_u64().unwrap() >= revision_before + 1);
    assert_eq!(status_json["syncing"], false);
    assert!(status_json["last_sync_at"].is_string());
}

#[tokio::test]
async fn caldav_pull_interval_is_configurable_per_account() {
    let mock = MockState::new();
    let server_url = spawn_mock(mock.clone()).await;
    let state = AppState::in_memory().expect("app state");
    let router = app(state.clone());

    let (status, body) = send(
        &router,
        Method::POST,
        "/api/caldav/accounts",
        Some(json!({
            "name": "Fast",
            "server_url": server_url,
            "username": "alice",
            "password": "secret",
            "sync_interval_secs": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let fast = parse(&body);
    assert_eq!(fast["account"]["sync_interval_secs"], 1);
    let fast_list_id = fast["lists"][0]["id"].as_i64().unwrap();

    let (status, body) = send(
        &router,
        Method::POST,
        "/api/caldav/accounts",
        Some(json!({
            "name": "Manual",
            "server_url": server_url,
            "username": "alice",
            "password": "secret",
            "sync_interval_secs": 0
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let manual = parse(&body);
    assert_eq!(manual["account"]["sync_interval_secs"], 0);
    let manual_account_id = manual["account"]["id"].as_i64().unwrap();
    let manual_list_id = manual["lists"][0]["id"].as_i64().unwrap();

    tasks_rs::sync::start_worker(
        &state,
        std::time::Duration::from_millis(50),
        std::time::Duration::from_millis(30),
    );
    mock.add_item(
        "per-account.ics",
        &remote_ics("per-account", "Per account task"),
        "\"etag-pa\"",
    );

    // The account with a one second interval pulls the task.
    assert!(
        wait_until(
            || {
                let conn = state.db.lock().unwrap();
                db::tasks_for_list_including_deleted(&conn, fast_list_id)
                    .unwrap()
                    .iter()
                    .any(|task| task.title == "Per account task")
            },
            std::time::Duration::from_secs(3),
        )
        .await,
        "fast account did not pull the remote task"
    );

    // The manual account does not pull on its own.
    {
        let conn = state.db.lock().unwrap();
        assert!(db::tasks_for_list_including_deleted(&conn, manual_list_id)
            .unwrap()
            .is_empty());
    }

    // Switching the manual account to a one second interval starts pulling it.
    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/caldav/accounts/{manual_account_id}"),
        Some(json!({ "sync_interval_secs": 1 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(parse(&body)["sync_interval_secs"], 1);
    assert!(
        wait_until(
            || {
                let conn = state.db.lock().unwrap();
                db::tasks_for_list_including_deleted(&conn, manual_list_id)
                    .unwrap()
                    .iter()
                    .any(|task| task.title == "Per account task")
            },
            std::time::Duration::from_secs(3),
        )
        .await,
        "updated account interval did not trigger a pull"
    );

    let (status, body) = send(
        &router,
        Method::PUT,
        &format!("/api/caldav/accounts/{manual_account_id}"),
        Some(json!({ "sync_interval_secs": 3_000_000 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let (status, body) = send(
        &router,
        Method::PUT,
        "/api/caldav/accounts/99999",
        Some(json!({ "sync_interval_secs": 60 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}
