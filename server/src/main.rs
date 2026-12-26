//! AkulavBox: a self-hosted personal cloud. One account for Trove (encrypted files and media) and Tick
//! (tasks), with an Admin console and an AI connector (MCP). Made by Akulav.
//!
//! Start-up: configuration, the data folder's layout, the databases (migrated in place, so an older
//! instance upgrades by starting this one), then one HTTP server for every page and API.

mod account;
mod activity;
mod apps;
mod assets;
mod auth;
mod backup;
mod changes;
mod config;
mod connector;
mod db;
mod disk;
mod error;
mod http;
mod idle;
mod instance;
mod js;
mod layout;
mod limits;
mod session;
mod settings;
mod state;
mod statics;
mod tasks;
mod trove;
mod util;

use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderName, Method};
use axum::middleware;
use tower_http::cors::{AllowOrigin, CorsLayer};

use crate::config::Config;
use crate::db::Db;
use crate::state::AppState;

pub const NAME: &str = "AkulavBox";
pub const AUTHOR: &str = "Akulav";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Asked for from Admin (a restart applies a staged restore): stops the server like a signal does.
pub static RESTART: tokio::sync::Notify = tokio::sync::Notify::const_new();

#[tokio::main]
async fn main() {
    let cfg = Config::load();
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_new(&cfg.log_level).unwrap_or_else(|_| "info".into()))
        .with_target(false)
        .init();
    let (problems, warnings) = cfg.validate();
    for w in &warnings {
        tracing::warn!("[config] Warning: {w}");
    }
    if !problems.is_empty() {
        for p in &problems {
            tracing::error!("[config] {p}");
        }
        std::process::exit(1);
    }
    // `akulavbox backup …`: the command-line backup tool, instead of the server
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("backup") {
        let rest = args[1..].to_vec();
        let done = tokio::task::spawn_blocking(move || backup::cli::run(&cfg, &rest)).await;
        if let Err(e) = done.map_err(anyhow::Error::from).and_then(|r| r) {
            eprintln!("\n{e:#}");
            std::process::exit(1);
        }
        return;
    }
    if let Err(e) = run(cfg).await {
        tracing::error!("{e:#}");
        std::process::exit(1);
    }
}

async fn run(cfg: Config) -> anyhow::Result<()> {
    apps::retire_deleted(&cfg);
    // a restore staged from Admin is swapped in before anything opens the database
    if let Some(restored) = backup::restore::apply_pending(&cfg)? {
        let _ = backup::restore::RESTORED.set(restored);
    }
    let (conn, outcome) = db::open(&cfg)?;
    let db = Db::new(conn);
    let tasks = Db::new(tasks::db::open(&tasks::db::path(&cfg), true)?);
    db.call(|c| trove::library::migrate_layout(c)).await?;
    let state = AppState::new(cfg, db, tasks);
    trove::sync::listen(&state);
    account::admin::mark_started();
    if let Some(r) = backup::restore::RESTORED.get() {
        let detail = format!(
            "Backup from {}: {} accounts, {} files. The replaced data is in {}",
            crate::js::string(r.get("created_at")),
            crate::js::string(r.get("users")),
            crate::js::string(r.get("files")),
            crate::js::string(r.get("previous")),
        );
        activity::log_async(&state, activity::Who::default(), "backup.restored", None, Some(detail)).await;
    }
    state.assets.check_tailwind();

    let app = router(&state);
    // the AI connector calls the apps' own routes through the finished router
    let _ = state.router.set(app.clone().with_state(state.clone()));

    let addr: SocketAddr = format!("{}:{}", state.cfg.host, state.cfg.port).parse()?;
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            anyhow::bail!("Port {} is already in use. Set PORT in .env to use another one.", state.cfg.port)
        }
        Err(e) => return Err(e.into()),
    };
    instance::claim(&state.cfg.storage_dir, state.cfg.port);
    tracing::info!("{NAME} v{VERSION} by {AUTHOR} is running on http://localhost:{}", state.cfg.port);
    tracing::info!("  storage: {}", state.cfg.storage_dir.display());
    for note in &state.cfg.layout_notes {
        tracing::info!("  {}", note.text);
    }
    if let Some(b) = &outcome.backup {
        tracing::info!("  database upgraded from schema {} to {} (backup: {})", outcome.from, outcome.to, b);
    }

    background(&state);
    trove::downloader::start(&state);
    backup::schedule::start(&state);
    let service = app.with_state(state.clone()).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service).with_graceful_shutdown(shutdown_signal()).await?;

    tracing::info!("shutting down…");
    for d in [&state.db, &state.tasks] {
        let _ = d.lock().execute_batch("PRAGMA wal_checkpoint(TRUNCATE)");
    }
    instance::release(&state.cfg.storage_dir);
    Ok(())
}

/// Every route, with the layers around them (the last added runs first).
fn router(state: &AppState) -> Router<AppState> {
    Router::new()
        .merge(account::router())
        .merge(trove::routes::router())
        .merge(backup::router())
        .merge(connector::router())
        .merge(tasks::router(state))
        .fallback(account::hub::static_or_404)
        .layer(middleware::from_fn(http::gzip_json))
        .layer(middleware::from_fn_with_state(state.clone(), changes::hook))
        .layer(middleware::from_fn_with_state(state.clone(), http::context))
        .layer(middleware::from_fn_with_state(state.clone(), assets::layer))
        .layer(cors(&state.cfg))
        // the connector's endpoints answer any origin (bearer tokens only), outside the CORS layer
        .layer(middleware::from_fn(connector::open_cors))
        // a bug that panics answers this one request with a 500, logged, instead of a dropped connection
        .layer(tower_http::catch_panic::CatchPanicLayer::custom(panicked))
}

fn panicked(err: Box<dyn std::any::Any + Send + 'static>) -> axum::response::Response {
    let what = err.downcast_ref::<String>().map(String::as_str).or_else(|| err.downcast_ref::<&str>().copied()).unwrap_or("unknown");
    tracing::error!("a request panicked: {what}");
    axum::response::IntoResponse::into_response(crate::error::AppError::internal())
}

fn cors(cfg: &Config) -> CorsLayer {
    let origins: Vec<_> = cfg.cors_origins.iter().filter_map(|o| o.parse().ok()).collect();
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods([Method::GET, Method::HEAD, Method::POST, Method::PUT, Method::PATCH, Method::DELETE])
        .expose_headers([HeaderName::from_static("x-refresh-token")])
}

/// Work that runs on its own: memory given back when quiet, and an hourly sweep.
fn background(state: &AppState) {
    let st = state.clone();
    state.idle.spawn(idle::after(), move || {
        for d in [&st.db, &st.tasks] {
            let _ = d.lock().execute_batch("PRAGMA shrink_memory");
        }
    });
    let st = state.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tick.tick().await;
            let cfg = st.cfg.clone();
            let r = st
                .db
                .call(move |c| {
                    connector::tokens::sweep(c)?;
                    account::devices::sweep(c)?;
                    trove::sync::prune(c)?;
                    // abandoned chunked uploads and backup uploads (older than a day)
                    trove::routes::files::clean_temp(&cfg.temp_dir);
                    activity::prune(c);
                    Ok(())
                })
                .await;
            let days = st.cfg.trash_days;
            let trash = trove::storage::purge_files(&st, move |c| trove::trash::take_expired(c, days)).await;
            if r.is_err() || trash.is_err() {
                tracing::error!("the hourly sweep failed");
            }
        }
    });
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = term => {},
        () = RESTART.notified() => {},
    }
}
