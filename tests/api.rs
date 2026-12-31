use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use tasks_rs::{app, AppState};
use tower::ServiceExt;

async fn request(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, String) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(value) => {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = app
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

fn test_app() -> Router {
    app(AppState::in_memory().expect("in-memory app"))
}

fn parse(body: &str) -> Value {
    serde_json::from_str(body).expect("json body")
}

#[tokio::test]
async fn home_page_renders_seeded_tasks_ui() {
    let app = test_app();
    let (status, body) = request(&app, Method::GET, "/", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("My Tasks"));
    assert!(body.contains("Buy groceries"));
    assert!(body.contains("Plan weekend trip"));
    assert!(body.contains("material-symbols-outlined"));
    assert!(body.contains("/static/app.css"));
    assert!(body.contains("rel=\"manifest\" href=\"/manifest.webmanifest\""));
    assert!(body.contains("viewport-fit=cover"));
    assert!(body.contains("name=\"theme-color\" content=\"#0061a4\""));
    assert!(body.contains("rel=\"apple-touch-icon\""));
    assert!(body.contains("Today"));
    assert!(body.contains("Completed"));
}

#[tokio::test]
async fn static_assets_are_served() {
    let app = test_app();
    let (status, css) = request(&app, Method::GET, "/static/app.css", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(css.contains("--primary"));
    assert!(css.contains(".floating-toolbar"));
    assert!(css.contains("height: 100dvh"));
    assert!(css.contains("env(safe-area-inset-bottom"));

    let (status, js) = request(&app, Method::GET, "/static/app.js", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(js.contains("toggle-task"));
    assert!(js.contains("serviceWorker.register('/sw.js')"));

    let (status, font) = request(
        &app,
        Method::GET,
        "/static/fonts/material-symbols-outlined.woff2",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!font.is_empty());

    let (status, manifest) = request(&app, Method::GET, "/manifest.webmanifest", None).await;
    assert_eq!(status, StatusCode::OK);
    let manifest: Value = parse(&manifest);
    assert_eq!(manifest["name"], "Tasks");
    assert_eq!(manifest["display"], "standalone");
    assert_eq!(manifest["start_url"], "/");
    assert_eq!(manifest["icons"].as_array().unwrap().len(), 4);
    assert!(manifest["icons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|icon| icon["purpose"] == "maskable"));

    let (status, sw) = request(&app, Method::GET, "/sw.js", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(sw.contains("tasks-rs-shell"));
    assert!(sw.contains("/offline.html"));
    assert!(sw.contains("skipWaiting"));

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/sw.js")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL).and_then(|value| value.to_str().ok()),
        Some("no-cache")
    );
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE).and_then(|value| value.to_str().ok()),
        Some("application/javascript; charset=utf-8")
    );

    let (status, offline) = request(&app, Method::GET, "/offline.html", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(offline.contains("Tasks is offline"));

    for path in [
        "/static/icons/icon.svg",
        "/static/icons/icon-192.png",
        "/static/icons/icon-512.png",
        "/static/icons/maskable-192.png",
        "/static/icons/maskable-512.png",
        "/static/icons/apple-touch-icon.png",
    ] {
        let (status, icon) = request(&app, Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert!(!icon.is_empty(), "{path}");
    }
}

#[tokio::test]
async fn task_crud_round_trip() {
    let app = test_app();
    let create_payload = json!({
        "list_id": 1,
        "title": "Test task",
        "notes": "Some notes",
        "due_date": null,
        "due_time": null,
        "start_date": null,
        "priority": 2,
        "completed": false,
        "recurrence": null,
        "place_id": null,
        "reminders": ["2030-01-02T09:30"],
        "tags": [1, 3],
        "subtasks": [
            { "title": "First subtask" },
            { "title": "Second subtask", "completed": true }
        ]
    });
    let (status, body) = request(&app, Method::POST, "/api/tasks", Some(create_payload)).await;
    assert_eq!(status, StatusCode::CREATED);
    let created = parse(&body);
    let id = created["id"].as_i64().expect("task id");
    assert_eq!(created["title"], "Test task");
    assert_eq!(created["priority"], 2);
    assert_eq!(created["tags"], json!([1, 3]));
    assert_eq!(created["reminders"], json!(["2030-01-02T09:30"]));

    let (status, body) = request(
        &app,
        Method::GET,
        &format!("/api/tasks/{id}/subtasks"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let subtasks = parse(&body);
    assert_eq!(subtasks.as_array().map(Vec::len), Some(2));
    assert_eq!(subtasks[0]["title"], "First subtask");
    assert_eq!(subtasks[0]["position"], 0);
    assert_eq!(subtasks[1]["title"], "Second subtask");
    assert_eq!(subtasks[1]["completed"], true);

    let (status, page) = request(
        &app,
        Method::GET,
        &format!("/?view=list-1&task={id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(page.contains("Test task"));
    assert!(page.contains("First subtask"));
    assert!(page.contains("Second subtask"));

    // Read the child ids from the editor so we can keep one, edit it, and remove the other.
    let child_ids: Vec<i64> = page
        .split("class=\"subtask-row")
        .skip(1)
        .filter_map(|chunk| {
            let rest = chunk.split("data-id=\"").nth(1)?;
            rest.split('"').next()?.parse::<i64>().ok()
        })
        .collect();
    assert_eq!(child_ids.len(), 2, "expected two rendered subtasks: {page}");

    let update_payload = json!({
        "list_id": 1,
        "title": "Updated task",
        "notes": "Updated notes",
        "due_date": "2030-01-01",
        "due_time": "10:30",
        "start_date": "2029-12-30",
        "priority": 3,
        "completed": false,
        "recurrence": "weekly",
        "place_id": 4,
        "reminders": [],
        "tags": [2],
        "subtasks": [
            { "id": child_ids[0], "title": "First subtask edited", "completed": true },
            { "title": "Third subtask", "completed": false }
        ]
    });
    let (status, body) = request(
        &app,
        Method::PUT,
        &format!("/api/tasks/{id}"),
        Some(update_payload),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let updated = parse(&body);
    assert_eq!(updated["title"], "Updated task");
    assert_eq!(updated["due_date"], "2030-01-01");
    assert_eq!(updated["due_time"], "10:30");
    assert_eq!(updated["start_date"], "2029-12-30");
    assert_eq!(updated["priority"], 3);
    assert_eq!(updated["recurrence"], "weekly");
    assert_eq!(updated["place_id"], 4);
    assert_eq!(updated["tags"], json!([2]));
    assert_eq!(updated["reminders"], json!([]));

    let (_, page) = request(
        &app,
        Method::GET,
        &format!("/?view=list-1&task={id}"),
        None,
    )
    .await;
    assert!(page.contains("Updated task"));
    assert!(page.contains("First subtask edited"));
    assert!(page.contains("Third subtask"));
    assert!(!page.contains("Second subtask"));

    // Complete, verify it leaves the open list and shows under Completed.
    let (status, body) = request(
        &app,
        Method::POST,
        &format!("/api/tasks/{id}/toggle"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&body)["completed"], true);
    let (_, page) = request(&app, Method::GET, "/?view=list-1", None).await;
    assert!(!page.contains("Updated task"));
    let (_, page) = request(&app, Method::GET, "/?view=completed", None).await;
    assert!(page.contains("Updated task"));

    // Toggle subtask collapse state.
    let (status, body) = request(
        &app,
        Method::POST,
        &format!("/api/tasks/{id}/toggle-subtasks"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&body)["collapsed"], true);

    // Clear nullable fields with null values.
    let clear_payload = json!({
        "list_id": 1,
        "title": "Updated task",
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
    });
    let (status, body) = request(
        &app,
        Method::PUT,
        &format!("/api/tasks/{id}"),
        Some(clear_payload),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let cleared = parse(&body);
    assert!(cleared["due_date"].is_null());
    assert!(cleared["due_time"].is_null());
    assert!(cleared["start_date"].is_null());
    assert!(cleared["recurrence"].is_null());
    assert!(cleared["place_id"].is_null());
    assert_eq!(cleared["tags"], json!([]));

    let (status, _) = request(
        &app,
        Method::DELETE,
        &format!("/api/tasks/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = request(
        &app,
        Method::DELETE,
        &format!("/api/tasks/{id}"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn views_filter_and_render_tasks() {
    let app = test_app();

    let (_, today) = request(&app, Method::GET, "/?view=today", None).await;
    assert!(today.contains("Buy groceries"));
    assert!(today.contains("Pay electricity bill"));
    assert!(today.contains("Call dentist"));
    assert!(!today.contains("TPS Reports"));

    let (_, upcoming) = request(&app, Method::GET, "/?view=upcoming", None).await;
    assert!(upcoming.contains("TPS Reports"));
    assert!(upcoming.contains("Plan weekend trip"));
    assert!(!upcoming.contains("Call dentist"));

    let (_, completed) = request(&app, Method::GET, "/?view=completed", None).await;
    assert!(completed.contains("Water the plants"));
    assert!(!completed.contains("Buy groceries"));

    let (_, calls) = request(&app, Method::GET, "/?view=tag-3", None).await;
    assert!(calls.contains("Call dentist"));
    assert!(calls.contains("Call Joe&#39;s Plumbing") || calls.contains("Call Joe's Plumbing"));
    assert!(!calls.contains("TPS Reports"));

    let (_, whole_foods) = request(&app, Method::GET, "/?view=place-4", None).await;
    assert!(whole_foods.contains("Buy groceries"));
    assert!(!whole_foods.contains("TPS Reports"));

    let (_, search) = request(&app, Method::GET, "/?view=search&q=tps", None).await;
    assert!(search.contains("TPS Reports"));
    assert!(!search.contains("Buy groceries"));

    let (_, empty_search) = request(&app, Method::GET, "/?view=search&q=zzzz", None).await;
    assert!(empty_search.contains("No results"));
}

#[tokio::test]
async fn lists_tags_and_places_crud() {
    let app = test_app();

    let (status, body) = request(
        &app,
        Method::POST,
        "/api/lists",
        Some(json!({ "name": "Reading", "color": "#9C27B0", "icon": "book" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let list_id = parse(&body)["id"].as_i64().expect("list id");

    let (_, page) = request(&app, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(page.contains("Reading"));
    assert!(page.contains("No tasks"));

    let (status, body) = request(
        &app,
        Method::PUT,
        &format!("/api/lists/{list_id}"),
        Some(json!({ "name": "Books", "color": "#0B8043", "icon": "book" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(parse(&body)["name"], "Books");

    let (status, _) = request(&app, Method::DELETE, &format!("/api/lists/{list_id}"), None).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = request(
        &app,
        Method::POST,
        "/api/tags",
        Some(json!({ "name": "Urgent", "color": "#D50000", "icon": "priority_high" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let tag_id = parse(&body)["id"].as_i64().expect("tag id");
    let (status, _) = request(&app, Method::DELETE, &format!("/api/tags/{tag_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = request(
        &app,
        Method::POST,
        "/api/places",
        Some(json!({ "name": "Library", "color": "#607D8B", "icon": "book" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let place_id = parse(&body)["id"].as_i64().expect("place id");
    let (status, _) = request(&app, Method::DELETE, &format!("/api/places/{place_id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // The last remaining list cannot be deleted; earlier deletes move tasks to another list.
    for id in [1, 2, 3] {
        let (status, _) = request(&app, Method::DELETE, &format!("/api/lists/{id}"), None).await;
        assert_eq!(status, StatusCode::OK, "delete list {id}");
    }
    let (status, body) = request(&app, Method::DELETE, "/api/lists/4", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body.contains("last list"));
}

#[tokio::test]
async fn missing_resources_return_not_found() {
    let app = test_app();
    let payload = json!({
        "list_id": 1,
        "title": "Nope",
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
    });
    let (status, _) = request(&app, Method::PUT, "/api/tasks/99999", Some(payload)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = request(&app, Method::POST, "/api/tasks/99999/toggle", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = request(&app, Method::POST, "/api/tasks/99999/toggle-subtasks", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = request(&app, Method::DELETE, "/api/tasks/99999", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = request(
        &app,
        Method::PUT,
        "/api/tags/99999",
        Some(json!({ "name": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn task_titles_are_html_escaped() {
    let app = test_app();
    let (status, _body) = request(
        &app,
        Method::POST,
        "/api/tasks",
        Some(json!({
            "list_id": 1,
            "title": "<script>alert('x')</script>",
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
    assert_eq!(status, StatusCode::CREATED);
    let (_, page) = request(&app, Method::GET, "/?view=list-1", None).await;
    assert!(!page.contains("<script>alert('x')</script>"));
    assert!(page.contains("&lt;script&gt;alert"));
}

#[tokio::test]
async fn settings_pages_render() {
    let app = test_app();
    for (section, marker) in [
        ("home", "Look and feel"),
        ("look", "Theme color"),
        ("defaults", "New task defaults"),
        ("task-list", "Show tag chips"),
        ("task-edit", "Show priority"),
        ("date-time", "Use 24-hour time"),
        ("navigation", "Show Tags"),
        ("sync", "CalDAV accounts"),
        ("backups", "Export backup"),
        ("advanced", "Clear completed tasks"),
        ("about", "tasks/tasks on GitHub"),
    ] {
        let (status, body) = request(
            &app,
            Method::GET,
            &format!("/?view=list-1&settings={section}"),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "section {section}");
        assert!(body.contains("settings-screen"), "section {section}");
        assert!(body.contains(marker), "section {section} missing {marker}");
    }
}

#[tokio::test]
async fn backup_export_and_clear_completed_tasks() {
    let app = test_app();
    let (status, body) = request(&app, Method::GET, "/api/backup", None).await;
    assert_eq!(status, StatusCode::OK);
    let backup = parse(&body);
    assert_eq!(backup["version"], 1);
    assert!(backup["lists"].as_array().unwrap().len() >= 4);
    assert!(backup["tags"].as_array().unwrap().len() >= 5);
    assert!(backup["places"].as_array().unwrap().len() >= 4);
    assert!(backup["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|task| task["title"] == "Buy groceries"));
    assert!(backup.get("password").is_none());
    assert!(!body.contains("sync_interval_secs"));

    let completed_before = backup["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|task| task["completed"] == true)
        .count();
    assert!(completed_before >= 2);
    let (status, body) = request(&app, Method::POST, "/api/tasks/clear-completed", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(parse(&body)["deleted"].as_u64().unwrap() as usize, completed_before);
    let (_, completed) = request(&app, Method::GET, "/?view=completed", None).await;
    assert!(completed.contains("No tasks"));
    assert!(!completed.contains("Water the plants"));
    let (_, backup_body) = request(&app, Method::GET, "/api/backup", None).await;
    let backup_after = parse(&backup_body);
    assert!(!backup_after["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|task| task["completed"] == true));
    assert!(!backup_after["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .any(|task| task["title"] == "Water the plants"));
}

#[tokio::test]
async fn recurring_tasks_show_repeat_icon_instead_of_checkbox() {
    let app = test_app();
    let (_, work) = request(&app, Method::GET, "/?view=list-2", None).await;
    assert!(work.contains("TPS Reports"));
    assert!(work.contains(">repeat<"));
    assert!(work.contains("aria-label=\"Complete recurring task\""));
    assert!(!work.contains(">radio_button_unchecked<"));

    let (_, all) = request(&app, Method::GET, "/?view=all", None).await;
    assert!(all.contains("Call dentist"));
    assert!(all.contains(">repeat<"));
    assert!(all.contains(">radio_button_unchecked<"));

    let (_, completed) = request(&app, Method::GET, "/?view=completed", None).await;
    assert!(completed.contains("Water the plants"));
    assert!(completed.contains(">check_circle<"));
    assert!(!completed.contains("aria-label=\"Complete recurring task\""));

    let (_, backup_body) = request(&app, Method::GET, "/api/backup", None).await;
    let backup = parse(&backup_body);
    let tps_id = backup["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|task| task["title"] == "TPS Reports")
        .and_then(|task| task["id"].as_i64())
        .expect("TPS Reports id");
    let (_, editor) = request(
        &app,
        Method::GET,
        &format!("/?view=list-2&task={tps_id}"),
        None,
    )
    .await;
    assert!(editor.contains("id=\"editor-complete-icon\" aria-hidden=\"true\">repeat<"));
    assert!(editor.contains("id=\"editor-complete-label\">Mark completed<"));
}

fn position_of(haystack: &str, needle: &str) -> usize {
    haystack
        .find(needle)
        .unwrap_or_else(|| panic!("missing {needle}"))
}

#[tokio::test]
async fn sort_drawer_settings_control_order_grouping_and_visibility() {
    let app = test_app();

    let (status, body) = request(&app, Method::GET, "/api/sort-settings", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let defaults = parse(&body);
    assert_eq!(defaults["sort"], "due");
    assert_eq!(defaults["sort_asc"], true);
    assert_eq!(defaults["group"], "due");
    assert_eq!(defaults["group_asc"], true);
    assert_eq!(defaults["subtask_sort"], "manual");
    assert_eq!(defaults["show_completed"], false);
    assert_eq!(defaults["show_completed_subtasks"], true);
    assert_eq!(defaults["completed_at_bottom"], true);
    assert_eq!(defaults["show_unstarted"], true);

    // Changing the sort mode picks its natural default direction.
    let (status, body) = request(
        &app,
        Method::PUT,
        "/api/sort-settings",
        Some(json!({ "sort": "priority", "group": "none" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let settings = parse(&body);
    assert_eq!(settings["sort"], "priority");
    assert_eq!(settings["sort_asc"], false);
    assert_eq!(settings["group"], "none");

    let (_, page) = request(&app, Method::GET, "/?view=list-1", None).await;
    let pay = position_of(&page, "Pay electricity bill");
    let plan = position_of(&page, "Plan weekend trip");
    let dentist = position_of(&page, "Call dentist");
    let groceries = position_of(&page, "Buy groceries");
    assert!(pay < plan, "high priority first");
    assert!(plan < dentist, "medium before low");
    assert!(dentist < groceries, "low before none");

    // Grouping by importance, descending puts High first.
    let (status, body) = request(
        &app,
        Method::PUT,
        "/api/sort-settings",
        Some(json!({ "group": "priority", "group_asc": false, "sort": "title" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, page) = request(&app, Method::GET, "/?view=list-1", None).await;
    let high = position_of(&page, "section-label\">High priority");
    let medium = position_of(&page, "section-label\">Medium priority");
    let low = position_of(&page, "section-label\">Low priority");
    let none = position_of(&page, "section-label\">No priority");
    assert!(high < medium && medium < low && low < none);

    // Subtasks follow their own sort setting.
    let (status, body) = request(
        &app,
        Method::PUT,
        "/api/sort-settings",
        Some(json!({
            "group": "none",
            "subtask_sort": "title",
            "subtask_asc": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, page) = request(&app, Method::GET, "/?view=list-1", None).await;
    let milk = position_of(&page, "Milk");
    let flour = position_of(&page, "Flour");
    let eggs = position_of(&page, "Eggs");
    let apples = position_of(&page, "Apples");
    assert!(milk < flour && flour < eggs && eggs < apples);

    // Completed visibility, bottom section and hidden completed subtasks.
    let (_, home) = request(&app, Method::GET, "/?view=list-3", None).await;
    assert!(!home.contains("Water the plants"));
    let (status, body) = request(
        &app,
        Method::PUT,
        "/api/sort-settings",
        Some(json!({
            "show_completed": true,
            "completed_at_bottom": true,
            "sort": "title"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, home) = request(&app, Method::GET, "/?view=list-3", None).await;
    let active = position_of(&home, "Clean out garage");
    let completed_header = position_of(&home, "section-label\">Completed");
    let completed_task = position_of(&home, "Water the plants");
    assert!(active < completed_header && completed_header < completed_task);
    assert!(home.contains("Sort tools"));

    let (status, body) = request(
        &app,
        Method::PUT,
        "/api/sort-settings",
        Some(json!({ "show_completed_subtasks": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, home) = request(&app, Method::GET, "/?view=list-3", None).await;
    assert!(!home.contains("Sort tools"));
    assert!(home.contains("Donate old clothes"));

    // Unstarted tasks can be hidden.
    let (status, body) = request(
        &app,
        Method::POST,
        "/api/tasks",
        Some(json!({
            "list_id": 1,
            "title": "Future start task",
            "notes": "",
            "due_date": null,
            "due_time": null,
            "start_date": "2030-01-01",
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
    let (status, body) = request(
        &app,
        Method::PUT,
        "/api/sort-settings",
        Some(json!({ "show_unstarted": false })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, page) = request(&app, Method::GET, "/?view=list-1", None).await;
    assert!(!page.contains("Future start task"));
    let (status, _) = request(
        &app,
        Method::PUT,
        "/api/sort-settings",
        Some(json!({ "show_unstarted": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, page) = request(&app, Method::GET, "/?view=list-1", None).await;
    assert!(page.contains("Future start task"));

    // Drawer markup: main + picker panels on lists, fewer panels while searching.
    assert!(page.contains("data-sort-panel=\"main\""));
    assert!(page.contains("data-sort-panel=\"group\""));
    assert!(page.contains("data-sort-panel=\"sort\""));
    assert!(page.contains("data-sort-panel=\"subtask\""));
    assert!(page.contains("data-sort-panel=\"completed\""));
    assert!(page.contains("data-action=\"sort-toggle\""));
    let (_, search) = request(&app, Method::GET, "/?view=search&q=tps", None).await;
    assert!(search.contains("data-sort-panel=\"sort\""));
    assert!(!search.contains("data-sort-panel=\"group\""));
}

#[tokio::test]
async fn completed_tasks_still_show_due_date_without_overdue_style() {
    let app = test_app();
    let (status, body) = request(
        &app,
        Method::PUT,
        "/api/sort-settings",
        Some(json!({ "group": "none", "show_completed": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // A completed task due today keeps its deadline label.
    let (_, completed) = request(&app, Method::GET, "/?view=completed", None).await;
    assert!(completed.contains("Water the plants"));
    assert!(completed.contains("class=\"task-due\">Today<"), "{completed}");

    // Completing an overdue task keeps its label but does not mark it overdue.
    let (_, backup_body) = request(&app, Method::GET, "/api/backup", None).await;
    let backup = parse(&backup_body);
    let pay_id = backup["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|task| task["title"] == "Pay electricity bill")
        .and_then(|task| task["id"].as_i64())
        .expect("Pay electricity bill id");
    let (_, today_before) = request(&app, Method::GET, "/?view=today", None).await;
    assert!(
        today_before.contains("class=\"task-due overdue\">Yesterday<"),
        "incomplete overdue task should be styled overdue"
    );
    let (status, body) = request(
        &app,
        Method::POST,
        &format!("/api/tasks/{pay_id}/toggle"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, completed) = request(&app, Method::GET, "/?view=completed", None).await;
    assert!(
        completed.contains("class=\"task-due\">Yesterday<"),
        "completed overdue task should show its deadline without overdue styling"
    );
    assert!(!completed.contains("class=\"task-due overdue\">Yesterday<"));
}

#[tokio::test]
async fn grouping_headers_match_mobile_app_formatting() {
    use chrono::{Datelike, Duration, Local};
    let app = test_app();
    let today = Local::now().date_naive();
    let date = |offset: i64| (today + Duration::days(offset)).format("%Y-%m-%d").to_string();

    let (status, body) = request(
        &app,
        Method::POST,
        "/api/lists",
        Some(json!({ "name": "Grouping Test", "color": "#4285F4", "icon": "list" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let list_id = parse(&body)["id"].as_i64().unwrap();

    let make = |title: &str, due: Option<&str>, start: Option<&str>| {
        json!({
            "list_id": list_id,
            "title": title,
            "notes": "",
            "due_date": due,
            "due_time": null,
            "start_date": start,
            "priority": 0,
            "completed": false,
            "recurrence": null,
            "place_id": null,
            "reminders": [],
            "tags": [],
            "subtasks": []
        })
    };
    let tasks = [
        make("Past due", Some(&date(-1)), None),
        make("Older overdue", Some(&date(-3)), None),
        make("Due today task", Some(&date(0)), Some(&date(0))),
        make("Due tomorrow task", Some(&date(1)), Some(&date(1))),
        make("Due soon task", Some(&date(2)), None),
        make("Due later task", Some(&date(8)), None),
        make("No due task", None, None),
    ];
    for task in tasks {
        let (status, body) = request(&app, Method::POST, "/api/tasks", Some(task)).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }

    let (status, body) = request(
        &app,
        Method::PUT,
        "/api/sort-settings",
        Some(json!({
            "group": "due",
            "group_asc": true,
            "sort": "title",
            "sort_asc": true,
            "show_completed": false
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, page) = request(&app, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    let soon = today + Duration::days(2);
    let later = today + Duration::days(8);
    let later_year = if later.year() == today.year() {
        String::new()
    } else {
        format!(", {}", later.year())
    };
    let later_label = format!(
        "Due {}, {} {}{}",
        later.format("%A"),
        later.format("%B"),
        later.day(),
        later_year
    );
    let overdue = position_of(&page, "section-label\">Overdue<");
    let due_today = position_of(&page, "section-label\">Due today<");
    let due_tomorrow = position_of(&page, "section-label\">Due tomorrow<");
    let due_soon = position_of(&page, &format!("section-label\">Due {}<", soon.format("%A")));
    let due_later = position_of(&page, &format!("section-label\">{later_label}<"));
    let no_due = position_of(&page, "section-label\">No due date<");
    assert!(overdue < due_today);
    assert!(due_today < due_tomorrow);
    assert!(due_tomorrow < due_soon);
    assert!(due_soon < due_later);
    assert!(due_later < no_due);
    assert_eq!(
        page.matches("section-label\">Overdue<").count(),
        1,
        "all overdue tasks share one Overdue group"
    );
    assert!(page.contains("Past due") && page.contains("Older overdue"));
    assert!(!page.contains("section-label\">Upcoming<"));
    assert!(!page.contains("section-label\">Later<"));

    // Start date grouping uses exact dates and Start <relative day> labels.
    let (status, body) = request(
        &app,
        Method::PUT,
        "/api/sort-settings",
        Some(json!({ "group": "start", "group_asc": true, "sort": "title" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, page) = request(&app, Method::GET, &format!("/?view=list-{list_id}"), None).await;
    assert!(page.contains("section-label\">Start today<"));
    assert!(page.contains("section-label\">Start tomorrow<"));
    assert!(page.contains("section-label\">No start date<"));
    assert!(!page.contains("section-label\">Started<"));

    // Created and modified grouping use their prefixes.
    for (group, expected) in [("created", "Created today"), ("modified", "Modified today")] {
        let (status, body) = request(
            &app,
            Method::PUT,
            "/api/sort-settings",
            Some(json!({ "group": group })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (_, page) = request(&app, Method::GET, &format!("/?view=list-{list_id}"), None).await;
        assert!(
            page.contains(&format!("section-label\">{expected}<")),
            "missing {expected}"
        );
    }
}

#[tokio::test]
async fn start_date_time_and_relative_modes_round_trip() {
    let app = test_app();

    let (status, body) = request(
        &app,
        Method::POST,
        "/api/tasks",
        Some(json!({
            "list_id": 1,
            "title": "Relative start task",
            "notes": "",
            "due_date": "2030-01-10",
            "due_time": "09:30",
            "start_date": null,
            "start_time": "08:00",
            "start_relative": "day_before_due",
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
    let task = parse(&body);
    let id = task["id"].as_i64().unwrap();
    assert_eq!(task["start_date"], "2030-01-09");
    assert_eq!(task["start_time"], "08:00");
    assert_eq!(task["start_relative"], "day_before_due");

    let (status, body) = request(
        &app,
        Method::PUT,
        &format!("/api/tasks/{id}"),
        Some(json!({
            "list_id": 1,
            "title": "Relative start task",
            "notes": "",
            "due_date": "2030-01-20",
            "due_time": "09:30",
            "start_date": "2030-01-09",
            "start_time": "08:00",
            "start_relative": "day_before_due",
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
    let task = parse(&body);
    assert_eq!(task["start_date"], "2030-01-19");
    assert_eq!(task["start_time"], "08:00");
    assert_eq!(task["start_relative"], "day_before_due");

    let (status, body) = request(
        &app,
        Method::PUT,
        &format!("/api/tasks/{id}"),
        Some(json!({
            "list_id": 1,
            "title": "Relative start task",
            "notes": "",
            "due_date": "2030-01-20",
            "due_time": "09:30",
            "start_date": null,
            "start_time": "08:00",
            "start_relative": "due_time",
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
    let task = parse(&body);
    assert_eq!(task["start_date"], "2030-01-20");
    assert_eq!(task["start_time"], "09:30");
    assert_eq!(task["start_relative"], "due_time");

    let (_, page) = request(
        &app,
        Method::GET,
        &format!("/?view=list-1&task={id}"),
        None,
    )
    .await;
    assert!(page.contains("id=\"editor-start-value\">Due time<"));
    assert!(page.contains("id=\"editor-start-relative\" value=\"due_time\""));

    let (status, body) = request(
        &app,
        Method::PUT,
        &format!("/api/tasks/{id}"),
        Some(json!({
            "list_id": 1,
            "title": "Relative start task",
            "notes": "",
            "due_date": "2030-01-20",
            "due_time": "09:30",
            "start_date": "2030-02-01",
            "start_time": "07:15",
            "start_relative": null,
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
    let task = parse(&body);
    assert_eq!(task["start_date"], "2030-02-01");
    assert_eq!(task["start_time"], "07:15");
    assert!(task["start_relative"].is_null());

    let (_, page) = request(&app, Method::GET, "/?view=list-1&task=1", None).await;
    assert!(page.contains("id=\"date-shortcuts\""));
    assert!(page.contains("id=\"date-grid\""));
    assert!(page.contains("id=\"date-picker-month\""));
    assert!(page.contains("id=\"time-shortcuts\""));
    assert!(page.contains("id=\"modal-time\""));
    assert!(page.contains("id=\"time-dial\""));
}

#[tokio::test]
async fn custom_recurrence_round_trip_and_render() {
    let app = test_app();

    let (status, body) = request(
        &app,
        Method::POST,
        "/api/tasks",
        Some(json!({
            "list_id": 1,
            "title": "Custom repeat task",
            "notes": "",
            "due_date": "2030-01-10",
            "due_time": null,
            "start_date": null,
            "priority": 0,
            "completed": false,
            "recurrence": "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=5",
            "place_id": null,
            "reminders": [],
            "tags": [],
            "subtasks": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let task = parse(&body);
    let id = task["id"].as_i64().unwrap();
    assert_eq!(
        task["recurrence"],
        "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=5"
    );

    let (_, page) = request(
        &app,
        Method::GET,
        &format!("/?view=list-1&task={id}"),
        None,
    )
    .await;
    assert!(page.contains("Repeats every 2 weeks on Mon, Wed, occurs 5 times"));
    assert!(page.contains("id=\"modal-recurrence-custom\""));
    assert!(page.contains("id=\"recurrence-interval\""));
    assert!(page.contains("id=\"recurrence-frequency\""));
    assert!(page.contains("id=\"recurrence-weekdays\""));
    assert!(page.contains("id=\"recurrence-monthly-option\""));
    assert!(page.contains("id=\"recurrence-count\""));
    assert!(page.contains("id=\"recurrence-end-date\""));

    let (status, body) = request(
        &app,
        Method::PUT,
        &format!("/api/tasks/{id}"),
        Some(json!({
            "list_id": 1,
            "title": "Custom repeat task",
            "notes": "",
            "due_date": "2030-01-31",
            "due_time": null,
            "start_date": null,
            "priority": 0,
            "completed": false,
            "recurrence": "FREQ=MONTHLY;BYMONTHDAY=-1;UNTIL=20301231",
            "place_id": null,
            "reminders": [],
            "tags": [],
            "subtasks": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let task = parse(&body);
    assert_eq!(task["recurrence"], "FREQ=MONTHLY;BYMONTHDAY=-1;UNTIL=20301231");

    let (_, page) = request(
        &app,
        Method::GET,
        &format!("/?view=list-1&task={id}"),
        None,
    )
    .await;
    assert!(page.contains("Repeats monthly on the last day, ends on December 31, 2030"));

    let (status, body) = request(
        &app,
        Method::PUT,
        &format!("/api/tasks/{id}"),
        Some(json!({
            "list_id": 1,
            "title": "Custom repeat task",
            "notes": "",
            "due_date": "2030-01-31",
            "due_time": null,
            "start_date": null,
            "priority": 0,
            "completed": false,
            "recurrence": "weekly",
            "place_id": null,
            "reminders": [],
            "tags": [],
            "subtasks": []
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(parse(&body)["recurrence"], "weekly");
    let (_, page) = request(
        &app,
        Method::GET,
        &format!("/?view=list-1&task={id}"),
        None,
    )
    .await;
    assert!(page.contains("Repeats weekly"));
}
