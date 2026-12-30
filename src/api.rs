use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde_json::json;

use crate::caldav::{self, ConnectedAccount, SyncStats};
use crate::models::{
    CalDavAccount, CalDavAccountInput, CalDavAccountUpdateInput, EntityInput, Place, Tag, Task,
    TaskInput, TaskList,
};
use crate::view::{
    default_completed_ascending, default_group_ascending, default_sort_ascending,
    default_subtask_ascending, normalize_completed_sort, normalize_group_mode,
    normalize_sort_mode, normalize_subtask_sort, SortSettings,
};
use crate::{db, AppState};

pub struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: message.into(),
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    }
}

impl From<caldav::CalDavError> for ApiError {
    fn from(error: caldav::CalDavError) -> Self {
        Self::new(error.status(), error.message())
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(error: rusqlite::Error) -> Self {
        Self::internal(error.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

pub fn api_router() -> Router<AppState> {
    Router::new()
        .route("/tasks", post(create_task))
        .route("/tasks/clear-completed", post(clear_completed_tasks_handler))
        .route("/tasks/{id}", put(update_task).delete(delete_task_handler))
        .route("/tasks/{id}/subtasks", get(get_task_subtasks))
        .route("/tasks/{id}/toggle", post(toggle_task))
        .route("/tasks/{id}/toggle-subtasks", post(toggle_subtasks))
        .route("/lists", post(create_list))
        .route("/lists/{id}", put(update_list).delete(delete_list_handler))
        .route("/tags", post(create_tag))
        .route("/tags/{id}", put(update_tag).delete(delete_tag_handler))
        .route("/places", post(create_place))
        .route("/places/{id}", put(update_place).delete(delete_place_handler))
        .route("/caldav/accounts", post(connect_caldav_account))
        .route(
            "/caldav/accounts/{id}",
            put(update_caldav_account).delete(delete_caldav_account_handler),
        )
        .route("/caldav/sync", post(sync_caldav))
        .route("/caldav/status", get(caldav_status))
        .route("/backup", get(backup_export))
        .route("/sort-settings", get(get_sort_settings).put(update_sort_settings))
}

async fn create_task(
    State(state): State<AppState>,
    Json(input): Json<TaskInput>,
) -> Result<(StatusCode, Json<Task>), ApiError> {
    let task = {
        let conn = state
            .db
            .lock()
            .map_err(|_| ApiError::internal("database lock poisoned"))?;
        db::create_task(&conn, &input)?
    };
    state.request_sync(task.list_id);
    Ok((StatusCode::CREATED, Json(task)))
}

async fn update_task(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<TaskInput>,
) -> Result<Json<Task>, ApiError> {
    let task = {
        let conn = state
            .db
            .lock()
            .map_err(|_| ApiError::internal("database lock poisoned"))?;
        db::update_task(&conn, id, &input)?
    };
    match task {
        Some(task) => {
            state.request_sync(task.list_id);
            Ok(Json(task))
        }
        None => Err(ApiError::not_found("Task not found")),
    }
}

async fn get_task_subtasks(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<Vec<Task>>, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    let tasks = db::all_tasks(&conn)?;
    let subtasks: Vec<Task> = tasks
        .into_iter()
        .filter(|task| task.parent_id == Some(id))
        .collect();
    Ok(Json(subtasks))
}

async fn delete_task_handler(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let list_id = {
        let conn = state
            .db
            .lock()
            .map_err(|_| ApiError::internal("database lock poisoned"))?;
        let Some(task) = db::get_task(&conn, id)? else {
            return Err(ApiError::not_found("Task not found"));
        };
        if !db::delete_task(&conn, id)? {
            return Err(ApiError::not_found("Task not found"));
        }
        task.list_id
    };
    state.request_sync(list_id);
    Ok(StatusCode::NO_CONTENT)
}

async fn toggle_task(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let task = {
        let conn = state
            .db
            .lock()
            .map_err(|_| ApiError::internal("database lock poisoned"))?;
        db::toggle_completed(&conn, id)?
    };
    match task {
        Some(task) => {
            state.request_sync(task.list_id);
            Ok(Json(json!({
                "id": task.id,
                "completed": task.completed,
            })))
        }
        None => Err(ApiError::not_found("Task not found")),
    }
}

async fn toggle_subtasks(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    match db::toggle_collapsed(&conn, id)? {
        Some(collapsed) => Ok(Json(json!({
            "id": id,
            "collapsed": collapsed,
        }))),
        None => Err(ApiError::not_found("Task not found")),
    }
}

async fn create_list(
    State(state): State<AppState>,
    Json(input): Json<EntityInput>,
) -> Result<(StatusCode, Json<TaskList>), ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    let list = db::create_list(&conn, &input)?;
    Ok((StatusCode::CREATED, Json(list)))
}

async fn update_list(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<EntityInput>,
) -> Result<Json<TaskList>, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    match db::update_list(&conn, id, &input)? {
        Some(list) => Ok(Json(list)),
        None => Err(ApiError::not_found("List not found")),
    }
}

async fn delete_list_handler(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM lists", [], |row| row.get(0))?;
    if count <= 1 {
        return Err(ApiError::bad_request("Cannot delete the last list"));
    }
    match db::delete_list(&conn, id)? {
        Some(other) => Ok(Json(json!({ "moved_to": other }))),
        None => Err(ApiError::not_found("List not found")),
    }
}

async fn create_tag(
    State(state): State<AppState>,
    Json(input): Json<EntityInput>,
) -> Result<(StatusCode, Json<Tag>), ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    let tag = db::create_tag(&conn, &input)?;
    Ok((StatusCode::CREATED, Json(tag)))
}

async fn update_tag(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<EntityInput>,
) -> Result<Json<Tag>, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    match db::update_tag(&conn, id, &input)? {
        Some(tag) => Ok(Json(tag)),
        None => Err(ApiError::not_found("Tag not found")),
    }
}

async fn delete_tag_handler(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    if db::delete_tag(&conn, id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("Tag not found"))
    }
}

async fn create_place(
    State(state): State<AppState>,
    Json(input): Json<EntityInput>,
) -> Result<(StatusCode, Json<Place>), ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    let place = db::create_place(&conn, &input)?;
    Ok((StatusCode::CREATED, Json(place)))
}

async fn update_place(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<EntityInput>,
) -> Result<Json<Place>, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    match db::update_place(&conn, id, &input)? {
        Some(place) => Ok(Json(place)),
        None => Err(ApiError::not_found("Place not found")),
    }
}

async fn delete_place_handler(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    if db::delete_place(&conn, id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("Place not found"))
    }
}

async fn connect_caldav_account(
    State(state): State<AppState>,
    Json(input): Json<CalDavAccountInput>,
) -> Result<(StatusCode, Json<ConnectedAccount>), ApiError> {
    let connected = caldav::connect_account(&state, input).await?;
    Ok((StatusCode::CREATED, Json(connected)))
}

async fn delete_caldav_account_handler(
    State(state): State<AppState>,
    Path(id): Path<i64>,
) -> Result<StatusCode, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    if db::delete_account(&conn, id)? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found("CalDAV account not found"))
    }
}

async fn sync_caldav(State(state): State<AppState>) -> Json<SyncStats> {
    let stats = caldav::sync_all_lists(&state).await;
    Json(stats)
}

async fn caldav_status(State(state): State<AppState>) -> Json<crate::sync::SyncStatusResponse> {
    Json(crate::sync::status(&state))
}

async fn update_caldav_account(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Json(input): Json<CalDavAccountUpdateInput>,
) -> Result<Json<CalDavAccount>, ApiError> {
    let Some(interval) = input.sync_interval_secs else {
        return Err(ApiError::bad_request("sync_interval_secs is required"));
    };
    if interval > 2_592_000 {
        return Err(ApiError::bad_request(
            "Pull refresh interval must be 0 (manual) or at most 2592000 seconds",
        ));
    }
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    match db::update_account_interval(&conn, id, interval)? {
        Some(account) => Ok(Json(account)),
        None => Err(ApiError::not_found("CalDAV account not found")),
    }
}

async fn backup_export(State(state): State<AppState>) -> Result<Json<serde_json::Value>, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    let lists = db::all_lists(&conn)?;
    let tags = db::all_tags(&conn)?;
    let places = db::all_places(&conn)?;
    let tasks = db::all_tasks(&conn)?;
    Ok(Json(json!({
        "version": 1,
        "exported_at": chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string(),
        "lists": lists,
        "tags": tags,
        "places": places,
        "tasks": tasks,
    })))
}

async fn clear_completed_tasks_handler(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    let (deleted, list_ids) = {
        let conn = state
            .db
            .lock()
            .map_err(|_| ApiError::internal("database lock poisoned"))?;
        db::clear_completed_tasks(&conn)?
    };
    for list_id in list_ids {
        state.request_sync(list_id);
    }
    Ok(Json(json!({ "deleted": deleted })))
}

#[derive(Default, serde::Deserialize)]
struct SortSettingsInput {
    sort: Option<String>,
    sort_asc: Option<bool>,
    group: Option<String>,
    group_asc: Option<bool>,
    subtask_sort: Option<String>,
    subtask_asc: Option<bool>,
    completed_sort: Option<String>,
    completed_asc: Option<bool>,
    show_completed: Option<bool>,
    show_completed_subtasks: Option<bool>,
    completed_at_bottom: Option<bool>,
    show_unstarted: Option<bool>,
}

async fn get_sort_settings(
    State(state): State<AppState>,
) -> Result<Json<SortSettings>, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    Ok(Json(SortSettings::load(&conn)?))
}

async fn update_sort_settings(
    State(state): State<AppState>,
    Json(input): Json<SortSettingsInput>,
) -> Result<Json<SortSettings>, ApiError> {
    let conn = state
        .db
        .lock()
        .map_err(|_| ApiError::internal("database lock poisoned"))?;
    let mut settings = SortSettings::load(&conn)?;
    if let Some(value) = input.sort {
        settings.sort = normalize_sort_mode(&value).to_string();
        if input.sort_asc.is_none() {
            settings.sort_asc = default_sort_ascending(&settings.sort);
        }
    }
    if let Some(value) = input.sort_asc {
        settings.sort_asc = value;
    }
    if let Some(value) = input.group {
        settings.group = normalize_group_mode(&value).to_string();
        if input.group_asc.is_none() {
            settings.group_asc = default_group_ascending(&settings.group);
        }
    }
    if let Some(value) = input.group_asc {
        settings.group_asc = value;
    }
    if let Some(value) = input.subtask_sort {
        settings.subtask_sort = normalize_subtask_sort(&value).to_string();
        if input.subtask_asc.is_none() {
            settings.subtask_asc = default_subtask_ascending(&settings.subtask_sort);
        }
    }
    if let Some(value) = input.subtask_asc {
        settings.subtask_asc = value;
    }
    if let Some(value) = input.completed_sort {
        settings.completed_sort = normalize_completed_sort(&value).to_string();
        if input.completed_asc.is_none() {
            settings.completed_asc = default_completed_ascending(&settings.completed_sort);
        }
    }
    if let Some(value) = input.completed_asc {
        settings.completed_asc = value;
    }
    if let Some(value) = input.show_completed {
        settings.show_completed = value;
    }
    if let Some(value) = input.show_completed_subtasks {
        settings.show_completed_subtasks = value;
    }
    if let Some(value) = input.completed_at_bottom {
        settings.completed_at_bottom = value;
    }
    if let Some(value) = input.show_unstarted {
        settings.show_unstarted = value;
    }
    let pairs = [
        ("sort", settings.sort.clone()),
        ("sort_asc", bool_setting(settings.sort_asc)),
        ("group", settings.group.clone()),
        ("group_asc", bool_setting(settings.group_asc)),
        ("subtask_sort", settings.subtask_sort.clone()),
        ("subtask_asc", bool_setting(settings.subtask_asc)),
        ("completed_sort", settings.completed_sort.clone()),
        ("completed_asc", bool_setting(settings.completed_asc)),
        ("show_completed", bool_setting(settings.show_completed)),
        ("show_completed_subtasks", bool_setting(settings.show_completed_subtasks)),
        ("completed_at_bottom", bool_setting(settings.completed_at_bottom)),
        ("show_unstarted", bool_setting(settings.show_unstarted)),
    ];
    for (key, value) in pairs {
        db::set_setting(&conn, key, &value)?;
    }
    Ok(Json(SortSettings::load(&conn)?))
}

fn bool_setting(value: bool) -> String {
    if value {
        "1".into()
    } else {
        "0".into()
    }
}
