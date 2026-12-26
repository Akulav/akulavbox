//! The change log: every successful change in every app (anything that isn't a GET), recorded in the
//! activity log as `change.<app>`, with who made it and whether it came from the page or from an AI
//! connector. It wraps the server's responses, so a new route is covered without logging it by hand.
//!
//! AI connector tools call the apps' routes in the process (`connector::tools`). Each of those requests
//! carries a one-time id that only the server knows, so "via connector" can't be claimed from outside.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{Method, header};
use axum::middleware::Next;
use axum::response::Response;
use regex::Regex;
use serde_json::Value;

use crate::activity::{self, Entry, Who};
use crate::apps::APPS;
use crate::auth::TokenAuth;
use crate::http::Ctx;
use crate::state::AppState;

pub const VIA_HEADER: &str = "x-akb-via";

/// In a response's extensions: this one isn't a change worth a row (a chunk of an upload that goes on, a
/// preview the page made by itself).
#[derive(Clone, Copy)]
pub struct Quiet;

/// One-time ids → label, for requests the connector makes; forgotten after a minute.
#[derive(Default)]
pub struct Via(Mutex<HashMap<String, (String, Instant)>>);

impl Via {
    pub fn token(&self, label: &str) -> String {
        let id = crate::util::random_hex(16);
        let mut m = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        m.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(60));
        m.insert(id.clone(), (label.to_owned(), Instant::now()));
        id
    }
    fn label(&self, id: &str) -> Option<String> {
        let m = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        m.get(id).filter(|(_, at)| at.elapsed() < Duration::from_secs(60)).map(|(l, _)| l.clone())
    }
}

static ACCOUNT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^/api/(login|logout|session|admin|user|connector|oauth|zip|files/dims)(/|$)").expect("valid regex"));
static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(\d+|[0-9a-f-]{16,}|[A-Za-z0-9_-]{20,})$").expect("valid regex"));
const COMMANDS: &[&str] = &[
    "trash",
    "restore",
    "delete",
    "move",
    "remove",
    "upload",
    "clear",
    "trim",
    "bulk",
    "order",
    "migrate",
    "prune",
    "refresh",
    "from-videos",
    "av1",
    "tools",
    "path",
    "cover",
    "favorite",
    "notes",
    "title",
    "name",
    "share",
    "content",
];

/// Which app a path belongs to. Trove's API is /api/…, minus the account's own routes.
pub fn app_of(path: &str) -> Option<&'static str> {
    for a in APPS.iter().filter(|a| !a.core) {
        if path.starts_with(a.path) {
            return Some(a.id);
        }
    }
    (path.starts_with("/api/") && !ACCOUNT.is_match(path)).then_some("box")
}

fn cap(s: &str, n: usize) -> String {
    if s.chars().count() > n { format!("{}…", crate::util::take_chars(s, n - 1)) } else { s.to_owned() }
}

fn name_in(body: Option<&Value>) -> String {
    let Some(Value::Object(b)) = body else { return String::new() };
    ["title", "name", "filename", "username", "label"]
        .iter()
        .find_map(|k| b.get(*k).and_then(Value::as_str).filter(|s| !s.trim().is_empty()))
        .map(|v| cap(&v.split_whitespace().collect::<Vec<_>>().join(" "), 80))
        .unwrap_or_default()
}

/// "Trove: Changed files › #abc… › name “a.txt”" from a request.
pub fn describe(method: &Method, path: &str, app: &str, body: Option<&Value>) -> (String, String) {
    let a = crate::apps::by_id(app).unwrap_or(&APPS[0]);
    let rest = if app == "box" { &path[1..] } else { path.get(a.path.len()..).unwrap_or("") };
    let mut parts: Vec<&str> = rest.split('/').filter(|s| !s.is_empty() && *s != "api").collect();
    let mut verb = match *method {
        Method::POST => "Added".to_owned(),
        Method::PUT | Method::PATCH => "Changed".to_owned(),
        Method::DELETE => "Deleted".to_owned(),
        ref m => m.to_string(),
    };
    if *method == Method::POST
        && let Some(last) = parts.last().filter(|l| COMMANDS.contains(l))
    {
        let mut c = last.chars();
        verb = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default().replace('-', " ");
        parts.pop();
    }
    let what: Vec<String> = parts
        .iter()
        .map(|s| {
            if ID.is_match(s) {
                format!("#{}", crate::util::take_chars(s, 12))
            } else {
                percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned()
            }
        })
        .collect();
    let name = name_in(body);
    let mut target = format!("{}: {verb} {}", a.name, what.join(" › "));
    if !name.is_empty() {
        target.push_str(&format!(" “{name}”"));
    }
    (target.trim().to_owned(), format!("{method} {}", cap(path, 300)))
}

/// The middleware: after a successful change, one row in the activity log.
pub async fn hook(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    if matches!(method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return next.run(req).await;
    }
    let path = req.uri().path().to_owned();
    let Some(app) = app_of(&path) else { return next.run(req).await };
    if path.starts_with("/api/connector") {
        return next.run(req).await;
    }

    // a small JSON or form body is read here for the item's name, then handed on unchanged
    let (parts, body) = req.into_parts();
    let ctype = parts.headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    let small = parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<usize>().ok())
        .is_some_and(|n| n <= 4 * 1024 * 1024);
    let readable = small && (ctype.starts_with("application/json") || ctype.starts_with("application/x-www-form-urlencoded"));
    let (body, parsed) = if readable {
        match axum::body::to_bytes(body, 4 * 1024 * 1024).await {
            Ok(bytes) => {
                let v = crate::http::parse_body(&ctype, &bytes).ok();
                (Body::from(bytes), v)
            }
            Err(_) => (Body::empty(), None),
        }
    } else {
        (body, None)
    };
    let via = parts.headers.get(VIA_HEADER).and_then(|v| v.to_str().ok()).and_then(|id| state.via.label(id));
    let ctx = parts.extensions.get::<Ctx>().cloned();
    let token_user = match parts.extensions.get::<TokenAuth>() {
        Some(TokenAuth::Ok(a)) => Some(a.clone()),
        _ => None,
    };
    let headers = parts.headers.clone();
    let res = next.run(Request::from_parts(parts, body)).await;
    if res.status().as_u16() >= 400 || res.extensions().get::<Quiet>().is_some() {
        return res;
    }

    let user = match token_user {
        Some(u) => Some(u),
        None => match &ctx {
            Some(ctx) => crate::session::user_of(&state, ctx, &headers).await.user.map(|(u, _)| u),
            None => None,
        },
    };
    if let Some(user) = user {
        let (target, detail) = describe(&method, &path, app, parsed.as_ref());
        let who = Who { id: Some(user.id), username: Some(user.username), ip: if via.is_some() { None } else { ctx.map(|c| c.ip) } };
        let action = format!("change.{app}");
        let _ = state
            .db
            .call(move |c| {
                activity::log(c, &who, &action, Entry { target: Some(&target), detail: Some(&detail), via: via.as_deref() });
                Ok(())
            })
            .await;
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn describes_changes_like_the_node_server() {
        let (t, d) =
            describe(&Method::PATCH, "/api/files/0f8c2a9e-1111-2222-3333-444455556666/name", "box", Some(&json!({ "name": "a.txt" })));
        assert_eq!(t, "Trove: Changed files › #0f8c2a9e-111 › name “a.txt”");
        assert_eq!(d, "PATCH /api/files/0f8c2a9e-1111-2222-3333-444455556666/name");
        let (t, _) = describe(&Method::POST, "/tasks/api/tasks", "tasks", Some(&json!({ "title": "Call  the bank" })));
        assert_eq!(t, "Tick: Added tasks “Call the bank”");
        let (t, _) = describe(&Method::POST, "/api/trash/restore", "box", None);
        assert_eq!(t, "Trove: Restore trash");
    }

    #[test]
    fn apps_by_path() {
        assert_eq!(app_of("/api/files/x"), Some("box"));
        assert_eq!(app_of("/api/user/profile"), None);
        assert_eq!(app_of("/tasks/api/tasks"), Some("tasks"));
        assert_eq!(app_of("/docs/api/x"), None);
    }
}
