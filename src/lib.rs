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
#[cfg(feature = "desktop")]
pub mod desktop;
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
        .route("/manifest.webmanifest", get(manifest))
        .route("/sw.js", get(service_worker))
        .route("/offline.html", get(offline))
        .route("/static/app.css", get(styles))
        .route("/static/app.js", get(scripts))
        .route("/static/fonts/material-symbols-outlined.woff2", get(material_font))
        .route("/static/fonts/roboto-latin.woff2", get(roboto_font))
        .route("/static/icons/icon.svg", get(icon_svg))
        .route("/static/icons/icon-192.png", get(icon_192))
        .route("/static/icons/icon-512.png", get(icon_512))
        .route("/static/icons/maskable-192.png", get(maskable_192))
        .route("/static/icons/maskable-512.png", get(maskable_512))
        .route("/static/icons/apple-touch-icon.png", get(apple_touch_icon))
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
const MANIFEST: &str = include_str!("../static/manifest.webmanifest");
const SERVICE_WORKER: &str = include_str!("../static/sw.js");
const OFFLINE_HTML: &str = include_str!("../static/offline.html");
const MATERIAL_FONT: &[u8] = include_bytes!("../static/fonts/material-symbols-outlined.woff2");
const ROBOTO_FONT: &[u8] = include_bytes!("../static/fonts/roboto-latin.woff2");
const ICON_SVG: &str = include_str!("../static/icons/icon.svg");
const ICON_192: &[u8] = include_bytes!("../static/icons/icon-192.png");
const ICON_512: &[u8] = include_bytes!("../static/icons/icon-512.png");
const MASKABLE_192: &[u8] = include_bytes!("../static/icons/maskable-192.png");
const MASKABLE_512: &[u8] = include_bytes!("../static/icons/maskable-512.png");
const APPLE_TOUCH_ICON: &[u8] = include_bytes!("../static/icons/apple-touch-icon.png");

fn static_response_with_cache(
    bytes: Vec<u8>,
    content_type: &'static str,
    cache_control: &'static str,
) -> Response {
    Response::builder()
        .header(CONTENT_TYPE, content_type)
        .header(CACHE_CONTROL, cache_control)
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn static_response(bytes: Vec<u8>, content_type: &'static str) -> Response {
    static_response_with_cache(bytes, content_type, "public, max-age=3600")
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

async fn manifest() -> Response {
    static_response(
        MANIFEST.as_bytes().to_vec(),
        "application/manifest+json; charset=utf-8",
    )
}

async fn service_worker() -> Response {
    static_response_with_cache(
        SERVICE_WORKER.as_bytes().to_vec(),
        "application/javascript; charset=utf-8",
        "no-cache",
    )
}

async fn offline() -> Response {
    static_response(OFFLINE_HTML.as_bytes().to_vec(), "text/html; charset=utf-8")
}

async fn material_font() -> Response {
    static_response(MATERIAL_FONT.to_vec(), "font/woff2")
}

async fn roboto_font() -> Response {
    static_response(ROBOTO_FONT.to_vec(), "font/woff2")
}

async fn icon_svg() -> Response {
    static_response(ICON_SVG.as_bytes().to_vec(), "image/svg+xml")
}

async fn icon_192() -> Response {
    static_response(ICON_192.to_vec(), "image/png")
}

async fn icon_512() -> Response {
    static_response(ICON_512.to_vec(), "image/png")
}

async fn maskable_192() -> Response {
    static_response(MASKABLE_192.to_vec(), "image/png")
}

async fn maskable_512() -> Response {
    static_response(MASKABLE_512.to_vec(), "image/png")
}

async fn apple_touch_icon() -> Response {
    static_response(APPLE_TOUCH_ICON.to_vec(), "image/png")
}
