use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use rusqlite::Connection;

pub mod api;
pub mod caldav;
pub mod db;
pub mod ical;
pub mod models;
pub mod recurrence;
pub mod render;
pub mod sync;
pub mod view;

use render::PageQuery;

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Mutex<Connection>>,
    revision: Arc<AtomicU64>,
    pub(crate) sync_coord: Arc<sync::SyncCoordinator>,
}

impl AppState {
    pub fn new(conn: Connection) -> Self {
        Self {
            db: Arc::new(Mutex::new(conn)),
            revision: Arc::new(AtomicU64::new(0)),
            sync_coord: Arc::new(sync::SyncCoordinator::new()),
        }
    }

    pub fn in_memory() -> rusqlite::Result<Self> {
        Ok(Self::new(db::open(":memory:")?))
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::SeqCst)
    }

    pub fn bump_revision(&self) {
        self.revision.fetch_add(1, Ordering::SeqCst);
    }

    /// Queues a debounced sync for the list containing a changed task.
    /// Local lists are filtered out by the worker.
    pub fn request_sync(&self, list_id: i64) {
        self.sync_coord.request(list_id);
    }
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/static/app.css", get(styles))
        .route("/static/app.js", get(scripts))
        .route("/static/fonts/material-symbols-outlined.woff2", get(material_font))
        .route("/static/fonts/roboto-latin.woff2", get(roboto_font))
        .nest("/api", api::api_router())
        .with_state(state)
}

async fn index(State(state): State<AppState>, Query(query): Query<PageQuery>) -> Response {
    let conn = match state.db.lock() {
        Ok(conn) => conn,
        Err(_) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "database lock poisoned").into_response()
        }
    };
    match render::render_page(&conn, &query, state.revision()) {
        Ok(html) => (
            [(CONTENT_TYPE, "text/html; charset=utf-8")],
            html,
        )
            .into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

const APP_CSS: &str = include_str!("../static/app.css");
const APP_JS: &str = include_str!("../static/app.js");
const MATERIAL_FONT: &[u8] = include_bytes!("../static/fonts/material-symbols-outlined.woff2");
const ROBOTO_FONT: &[u8] = include_bytes!("../static/fonts/roboto-latin.woff2");

fn static_response(bytes: Vec<u8>, content_type: &'static str) -> Response {
    Response::builder()
        .header(CONTENT_TYPE, content_type)
        .header(CACHE_CONTROL, "public, max-age=3600")
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn styles() -> Response {
    static_response(APP_CSS.as_bytes().to_vec(), "text/css; charset=utf-8")
}

async fn scripts() -> Response {
    static_response(
        APP_JS.as_bytes().to_vec(),
        "application/javascript; charset=utf-8",
    )
}

async fn material_font() -> Response {
    static_response(MATERIAL_FONT.to_vec(), "font/woff2")
}

async fn roboto_font() -> Response {
    static_response(ROBOTO_FONT.to_vec(), "font/woff2")
}
