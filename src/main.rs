use tasks_rs::{app, db, AppState};

#[tokio::main]
async fn main() {
    let db_path = std::env::var("TASKS_DB").unwrap_or_else(|_| "tasks.db".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3000);

    let conn = db::open(&db_path).expect("failed to open tasks database");
    let state = AppState::new(conn);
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
