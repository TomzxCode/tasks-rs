use std::time::Duration;

use tasks_rs::{app, db, sync, AppState};

#[tokio::main]
async fn main() {
    let db_path = std::env::var("TASKS_DB").unwrap_or_else(|_| "tasks.db".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3000);

    let sync_interval = std::env::var("CALDAV_SYNC_INTERVAL_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .filter(|value| *value > 0)
        .unwrap_or(30);
    let sync_debounce = std::env::var("CALDAV_AUTO_SYNC_DEBOUNCE_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(400);

    let conn = db::open(&db_path).expect("failed to open tasks database");
    let state = AppState::new(conn);
    sync::start_worker(
        &state,
        Duration::from_secs(sync_interval),
        Duration::from_millis(sync_debounce),
    );
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .expect("failed to bind port");
    println!("Tasks web UI listening on http://localhost:{port} (database: {db_path})");
    axum::serve(listener, app(state))
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("server error");
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
