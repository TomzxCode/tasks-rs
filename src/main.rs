// Hide the console window when the desktop app starts on Windows.
#![cfg_attr(
    all(windows, not(debug_assertions), feature = "desktop"),
    windows_subsystem = "windows"
)]

use std::path::PathBuf;
use std::time::Duration;

use tasks_rs::{app, db, sync, AppState};

const HELP: &str = "\
Tasks

Usage: tasks-rs [OPTIONS]

Options:
  --port <PORT>   Port to listen on in web mode (default: 3000, env: PORT)
  --db <PATH>     SQLite database file (default: tasks.db, env: TASKS_DB)
  --web           Force web server mode in a desktop build
  --version       Print the version
  -h, --help      Print this help

Environment:
  PORT, TASKS_DB, CALDAV_AUTO_SYNC_DEBOUNCE_MS, TASKS_DESKTOP_PORT
";

#[derive(Debug, PartialEq)]
struct Args {
    port: u16,
    db_path: PathBuf,
    #[allow(dead_code)]
    web: bool,
}

#[derive(Debug, PartialEq)]
enum Parsed {
    Run(Args),
    Help,
    Version,
}

fn parse_port(value: &str) -> Result<u16, String> {
    value
        .parse()
        .map_err(|_| "--port must be a number between 0 and 65535".to_string())
}

fn parse_args<I>(args: I, mut port: u16, mut db_path: PathBuf) -> Result<Parsed, String>
where
    I: IntoIterator<Item = String>,
{
    let mut web = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Parsed::Help),
            "--version" | "-V" => return Ok(Parsed::Version),
            "--web" => web = true,
            "--port" => {
                port = parse_port(&args.next().ok_or("--port requires a value")?)?;
            }
            "--db" => {
                db_path = PathBuf::from(args.next().ok_or("--db requires a value")?);
            }
            other => {
                if let Some(value) = other.strip_prefix("--port=") {
                    port = parse_port(value)?;
                } else if let Some(value) = other.strip_prefix("--db=") {
                    db_path = PathBuf::from(value);
                } else {
                    return Err(format!("unknown argument: {other}\n\n{HELP}"));
                }
            }
        }
    }
    Ok(Parsed::Run(Args { port, db_path, web }))
}

fn run_web(args: Args, sync_debounce: Duration) -> Result<(), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let conn = db::open(&args.db_path)?;
        let state = AppState::new(conn);
        sync::start_worker(&state, Duration::from_secs(1), sync_debounce);
        let listener = tokio::net::TcpListener::bind(("0.0.0.0", args.port)).await?;
        println!(
            "Tasks web UI listening on http://localhost:{} (database: {})",
            args.port,
            args.db_path.display()
        );
        axum::serve(listener, app(state))
            .with_graceful_shutdown(shutdown_signal())
            .await?;
        Ok::<(), Box<dyn std::error::Error>>(())
    })
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

fn main() {
    let default_port = std::env::var("PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(3000);
    let default_db = std::env::var("TASKS_DB")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("tasks.db"));
    let parsed = match parse_args(std::env::args().skip(1), default_port, default_db) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let args = match parsed {
        Parsed::Help => {
            print!("{HELP}");
            return;
        }
        Parsed::Version => {
            println!("tasks-rs {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        Parsed::Run(args) => args,
    };
    let sync_debounce = Duration::from_millis(
        std::env::var("CALDAV_AUTO_SYNC_DEBOUNCE_MS")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(400),
    );

    #[cfg(feature = "desktop")]
    {
        if !args.web {
            if let Err(error) = tasks_rs::desktop::run(&args.db_path, sync_debounce) {
                eprintln!("desktop mode failed to start: {error}");
                std::process::exit(1);
            }
            return;
        }
    }

    if let Err(error) = run_web(args, sync_debounce) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Parsed, String> {
        parse_args(
            args.iter().map(|arg| arg.to_string()),
            3000,
            PathBuf::from("tasks.db"),
        )
    }

    #[test]
    fn defaults_keep_web_mode_options() {
        assert_eq!(
            parse(&[]).unwrap(),
            Parsed::Run(Args {
                port: 3000,
                db_path: PathBuf::from("tasks.db"),
                web: false,
            })
        );
    }

    #[test]
    fn parses_flags_and_environment_defaults() {
        let parsed = parse_args(
            ["--web", "--port", "4100", "--db", "other.db"]
                .into_iter()
                .map(String::from),
            3000,
            PathBuf::from("tasks.db"),
        )
        .unwrap();
        assert_eq!(
            parsed,
            Parsed::Run(Args {
                port: 4100,
                db_path: PathBuf::from("other.db"),
                web: true,
            })
        );

        let parsed = parse(&["--port=4101", "--db=second.db"]).unwrap();
        assert_eq!(
            parsed,
            Parsed::Run(Args {
                port: 4101,
                db_path: PathBuf::from("second.db"),
                web: false,
            })
        );
    }

    #[test]
    fn help_version_and_errors() {
        assert_eq!(parse(&["--help"]).unwrap(), Parsed::Help);
        assert_eq!(parse(&["--version"]).unwrap(), Parsed::Version);
        assert!(parse(&["--port", "nope"]).unwrap_err().contains("--port"));
        assert!(parse(&["--port"]).unwrap_err().contains("--port"));
        assert!(parse(&["--db"]).unwrap_err().contains("--db"));
        assert!(parse(&["--unknown"])
            .unwrap_err()
            .contains("unknown argument"));
    }
}
