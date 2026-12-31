//! Native desktop shell, built with `--features desktop`.
//!
//! The desktop window is a webview around the same local Axum server the web
//! version uses. The server binds a fixed loopback port and the window loads
//! that address, so both builds share every route, API and asset, and browser
//! preferences stored in `localStorage` survive restarts.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use tauri::{WebviewUrl, WebviewWindowBuilder};

use crate::{app, db, sync, AppState};

/// Fixed loopback port so the webview keeps the same origin between launches.
const DEFAULT_DESKTOP_PORT: u16 = 38473;

fn parse_desktop_port(value: Option<&str>) -> Result<u16, String> {
    match value {
        Some(value) => value.parse::<u16>().map_err(|_| {
            format!("TASKS_DESKTOP_PORT must be a number between 0 and 65535: {value}")
        }),
        None => Ok(DEFAULT_DESKTOP_PORT),
    }
}

fn desktop_port() -> Result<u16, Box<dyn std::error::Error>> {
    let value = std::env::var("TASKS_DESKTOP_PORT").ok();
    parse_desktop_port(value.as_deref()).map_err(Into::into)
}

async fn bind_desktop(port: u16) -> std::io::Result<tokio::net::TcpListener> {
    match tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
        Ok(listener) => Ok(listener),
        Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
            eprintln!(
                "desktop port {port} is in use; using an ephemeral port for this launch (preferences stored in the window will not persist)"
            );
            tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await
        }
        Err(error) => Err(error),
    }
}

pub fn run(db_path: &Path, sync_debounce: Duration) -> Result<(), Box<dyn std::error::Error>> {
    let port = desktop_port()?;
    let conn = db::open(db_path)?;
    let state = AppState::new(conn);
    let (tx, rx) = mpsc::channel::<Result<SocketAddr, String>>();

    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                let _ = tx.send(Err(format!("failed to build the server runtime: {error}")));
                return;
            }
        };
        runtime.block_on(async move {
            let listener = match bind_desktop(port).await {
                Ok(listener) => listener,
                Err(error) => {
                    let _ = tx.send(Err(format!("could not bind the local server: {error}")));
                    return;
                }
            };
            let addr = match listener.local_addr() {
                Ok(addr) => addr,
                Err(error) => {
                    let _ = tx.send(Err(format!("could not read the local address: {error}")));
                    return;
                }
            };
            sync::start_worker(&state, Duration::from_secs(1), sync_debounce);
            if tx.send(Ok(addr)).is_err() {
                return;
            }
            println!("Tasks desktop server listening on http://{addr}");
            if let Err(error) = axum::serve(listener, app(state)).await {
                eprintln!("local server stopped: {error}");
            }
        });
    });

    let addr = rx
        .recv_timeout(Duration::from_secs(15))
        .map_err(|_| "timed out waiting for the local server")??;
    let url: tauri::Url = format!("http://{addr}").parse()?;

    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("Tasks")
                .inner_size(1280.0, 860.0)
                .min_inner_size(380.0, 600.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_defaults_and_validates_environment_value() {
        assert_eq!(parse_desktop_port(None), Ok(DEFAULT_DESKTOP_PORT));
        assert_eq!(parse_desktop_port(Some("41234")), Ok(41234));
        assert!(parse_desktop_port(Some("nope")).is_err());
        assert!(parse_desktop_port(Some("70000")).is_err());
    }

    #[tokio::test]
    async fn bind_falls_back_to_ephemeral_port_when_default_is_in_use() {
        let occupied = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .expect("bind occupied listener");
        let port = occupied.local_addr().expect("occupied address").port();
        let listener = bind_desktop(port).await.expect("bind desktop listener");
        assert_ne!(listener.local_addr().expect("desktop address").port(), port);
    }
}
