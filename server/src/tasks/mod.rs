//! Tick (/tasks): to-dos with lists (in groups), tags, checklists, due dates and repeats, shown as a board. Data in
//! DATA_DIR/tasks/tasks.db, accounts from AkulavBox (the shared sign-in cookie). The page (public/) is
//! Vue 3 with string templates, no build step.
//!
//! Around its own routes: a CSP that allows Vue's template compiler and the page's import map by hash,
//! an /api scope whose changes need `X-Requested-With: tasks` (cross-site forms can't set it), and the
//! page for every other path after the sign-in check.

pub mod connector;
pub mod db;
pub mod groups;
pub mod repeat;
pub mod store;
pub mod validate;

use std::sync::LazyLock;

use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use regex::Regex;
use serde_json::{Value, json};

use crate::auth::Account;
use crate::error::{AppError, AppResult};
use crate::http::{Ctx, JsonBody, Query, add_cookie};
use crate::state::AppState;

pub const VERSION: &str = "1.1.0";

/// The account signed in to Tick (from the shared cookie).
#[derive(Clone)]
struct TickUser(Account);

static IMPORT_MAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)<script type="importmap">(.*?)</script>"#).expect("valid regex"));

/// The page's CSP: Vue's template compiler ('unsafe-eval'), inline styles, and the import map by hash.
fn page_csp(html: &str) -> String {
    let hash = IMPORT_MAP.captures(html).map(|c| crate::assets::script_hash(&c[1])).unwrap_or_default();
    [
        "default-src 'self'".to_owned(),
        format!("script-src 'self' 'unsafe-eval' {hash}").trim().to_owned(),
        "style-src 'self' 'unsafe-inline'".into(),
        "font-src 'self'".into(),
        "img-src 'self' data:".into(),
        "connect-src 'self'".into(),
        "object-src 'none'".into(),
        "base-uri 'self'".into(),
        "form-action 'self'".into(),
        "frame-ancestors 'self'".into(),
    ]
    .join("; ")
}

/// The page's CSP, kept for as long as the page (its ETag) stays the same: every response carries it.
fn csp_of(p: &crate::assets::Page) -> String {
    static LAST: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match &*last {
        Some((etag, csp)) if *etag == p.etag => csp.clone(),
        _ => {
            let csp = page_csp(&p.html);
            *last = Some((p.etag.clone(), csp.clone()));
            csp
        }
    }
}

fn index_file(state: &AppState) -> std::path::PathBuf {
    state.cfg.web("apps/tasks/public/index.html")
}

/// Every request: the account from the cookie (a fresh cookie when it is a day old), the app's
/// headers, the CSRF header on changes, and JSON errors.
async fn scope(State(state): State<AppState>, ctx: Ctx, mut req: Request, next: Next) -> Response {
    let s = crate::session::user_of(&state, &ctx, req.headers()).await;
    if let Some((user, _)) = s.user {
        let id = user.id.clone();
        let ok = state.db.call(move |c| Ok(crate::apps::can_use(c, &id, "tasks"))).await.unwrap_or(false);
        if ok {
            let role = if user.is_admin() { "admin" } else { "user" }.to_owned();
            req.extensions_mut().insert(TickUser(Account { role, ..user }));
        }
    }
    let path = req.uri().path().to_owned();
    let is_api = path.starts_with("/tasks/api/");
    let mut res = if is_api
        && !matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        && req.headers().get("x-requested-with").and_then(|v| v.to_str().ok()) != Some("tasks")
    {
        crate::http::json_status(StatusCode::FORBIDDEN, json!({ "error": "Missing CSRF header" }))
    } else {
        next.run(req).await
    };
    if is_api && res.status().is_server_error() {
        res = crate::http::json_status(res.status(), json!({ "error": "Something went wrong on our side" }));
    }
    let csp = match state.assets.page_async(index_file(&state)).await {
        Ok(p) => csp_of(&p),
        Err(_) => String::new(),
    };
    let h = res.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&csp) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    h.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if is_api {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    if let Some(c) = s.set_cookie {
        add_cookie(&mut res, &c);
    }
    res
}

/// The signed-in account, for the API.
struct Signed(String, Account);

impl axum::extract::FromRequestParts<AppState> for Signed {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut axum::http::request::Parts, _: &AppState) -> Result<Self, Self::Rejection> {
        match parts.extensions.get::<TickUser>() {
            Some(TickUser(a)) => Ok(Signed(a.id.clone(), a.clone())),
            None => Err(AppError::unauthorized("Not signed in")),
        }
    }
}

pub fn router(state: &AppState) -> Router<AppState> {
    let api = Router::new()
        .route("/health", get(|| async { axum::Json(json!({ "ok": true, "version": VERSION })) }))
        .route("/bootstrap", get(bootstrap))
        .route("/tasks", get(open_tasks).post(create_task))
        .route("/tasks/done", get(done_tasks))
        .route("/tasks/reorder", post(reorder_tasks))
        .route("/tasks/clear-done", post(clear_done))
        .route("/tasks/{id}", get(task).patch(update_task).delete(delete_task))
        .route("/lists", get(lists).post(create_list))
        .route("/lists/reorder", post(reorder_lists))
        .route("/lists/{id}", axum::routing::patch(update_list).delete(delete_list))
        .route("/groups", post(create_group))
        .route("/groups/reorder", post(reorder_groups))
        .route("/groups/{id}", axum::routing::patch(update_group).delete(delete_group))
        .route("/tags", get(tags))
        .route("/tags/{tag}", axum::routing::patch(rename_tag).delete(delete_tag))
        .route("/prefs", get(prefs).patch(set_prefs))
        .fallback(|| async { crate::http::json_status(StatusCode::NOT_FOUND, json!({ "error": "Not found" })) });
    Router::new()
        .nest("/tasks/api", api)
        .route("/tasks", get(|| async { Redirect::permanent("/tasks/") }))
        .route("/tasks/", get(page))
        .route("/tasks/{*rest}", get(page_or_file))
        .layer(middleware::from_fn_with_state(state.clone(), scope))
}

async fn page(State(state): State<AppState>, headers: HeaderMap, req: Request) -> Response {
    if req.extensions().get::<TickUser>().is_none() {
        let next = req.uri().path_and_query().map_or("/tasks/", |p| p.as_str()).to_owned();
        return crate::http::found(&crate::session::login_url(Some(&next)));
    }
    match state.assets.page_async(index_file(&state)).await {
        Ok(p) => crate::assets::page_response(&headers, &p, None),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The page's own files (not index.html), else the page: its router handles every path.
async fn page_or_file(State(state): State<AppState>, Path(rest): Path<String>, headers: HeaderMap, req: Request) -> Response {
    // an API path no route took is a JSON 404, not the page
    if rest.starts_with("api/") {
        return crate::http::json_status(StatusCode::NOT_FOUND, json!({ "error": "Not found" }));
    }
    if rest != "index.html"
        && let Some(file) = crate::statics::safe_join(&state.cfg.web("apps/tasks/public"), &rest)
        && let Some(res) = crate::statics::send(&file, &headers, "public, max-age=0").await
    {
        return res;
    }
    page(State(state), headers, req).await
}

/// Tick's database work, in a transaction on its own connection.
async fn tx<R: Send + 'static>(state: &AppState, f: impl FnOnce(&rusqlite::Connection) -> AppResult<R> + Send + 'static) -> AppResult<R> {
    state.tasks.tx(f).await
}

/// The page sends its own date as ?today= or { today }, so "today" and repeats follow the person's
/// clock, not the server's.
fn today_of(body: Option<&Value>, q: &Query) -> String {
    let given = body.filter(|v| !v.is_null()).cloned().or_else(|| q.get("today").map(|s| json!(s)));
    validate::date(given.as_ref(), "The date").ok().flatten().unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string())
}

async fn bootstrap(State(state): State<AppState>, Signed(uid, user): Signed) -> AppResult<axum::Json<Value>> {
    let v = tx(&state, move |c| {
        Ok(json!({
            "user": { "id": user.id, "username": user.username, "role": user.role },
            "prefs": store::prefs(c, &uid)?,
            "lists": store::lists(c, &uid)?,
            "groups": groups::groups(c, &uid)?,
            "tasks": store::open_tasks(c, &uid)?,
        }))
    })
    .await?;
    Ok(axum::Json(v))
}

async fn open_tasks(State(state): State<AppState>, Signed(uid, _): Signed) -> AppResult<axum::Json<Value>> {
    Ok(axum::Json(json!({ "tasks": tx(&state, move |c| store::open_tasks(c, &uid)).await? })))
}

async fn done_tasks(State(state): State<AppState>, Signed(uid, _): Signed, q: Query) -> AppResult<axum::Json<Value>> {
    Ok(axum::Json(tx(&state, move |c| store::done_tasks(c, &uid, &q.0)).await?))
}

async fn task(State(state): State<AppState>, Signed(uid, _): Signed, Path(id): Path<String>) -> AppResult<axum::Json<Value>> {
    let id = validate::id_str(&id)?;
    Ok(axum::Json(json!({ "task": tx(&state, move |c| store::task_of(c, &uid, id)).await? })))
}

async fn create_task(State(state): State<AppState>, Signed(uid, _): Signed, body: JsonBody) -> AppResult<Response> {
    let t = tx(&state, move |c| store::create_task(c, &uid, body.obj())).await?;
    Ok((StatusCode::CREATED, axum::Json(json!({ "task": t }))).into_response())
}

async fn update_task(
    State(state): State<AppState>,
    Signed(uid, _): Signed,
    Path(id): Path<String>,
    q: Query,
    body: JsonBody,
) -> AppResult<axum::Json<Value>> {
    let id = validate::id_str(&id)?;
    let today = today_of(body.get("today"), &q);
    Ok(axum::Json(tx(&state, move |c| store::update_task(c, &uid, id, body.obj(), &today)).await?))
}

async fn delete_task(State(state): State<AppState>, Signed(uid, _): Signed, Path(id): Path<String>) -> AppResult<axum::Json<Value>> {
    let id = validate::id_str(&id)?;
    tx(&state, move |c| store::delete_task(c, &uid, id)).await?;
    Ok(axum::Json(json!({ "success": true })))
}

async fn reorder_tasks(State(state): State<AppState>, Signed(uid, _): Signed, body: JsonBody) -> AppResult<axum::Json<Value>> {
    tx(&state, move |c| store::reorder(c, &uid, body.get("ids"), "tasks")).await?;
    Ok(axum::Json(json!({ "success": true })))
}

async fn clear_done(State(state): State<AppState>, Signed(uid, _): Signed, body: JsonBody) -> AppResult<axum::Json<Value>> {
    let removed = tx(&state, move |c| store::clear_done(c, &uid, body.get("listId"))).await?;
    Ok(axum::Json(json!({ "removed": removed })))
}

async fn lists(State(state): State<AppState>, Signed(uid, _): Signed) -> AppResult<axum::Json<Value>> {
    Ok(axum::Json(tx(&state, move |c| Ok(json!({ "lists": store::lists(c, &uid)?, "groups": groups::groups(c, &uid)? }))).await?))
}

async fn create_list(State(state): State<AppState>, Signed(uid, _): Signed, body: JsonBody) -> AppResult<Response> {
    let l = tx(&state, move |c| store::create_list(c, &uid, body.obj())).await?;
    Ok((StatusCode::CREATED, axum::Json(json!({ "list": l }))).into_response())
}

async fn update_list(
    State(state): State<AppState>,
    Signed(uid, _): Signed,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<axum::Json<Value>> {
    let id = validate::id_str(&id)?;
    Ok(axum::Json(json!({ "list": tx(&state, move |c| store::update_list(c, &uid, id, body.obj())).await? })))
}

async fn delete_list(
    State(state): State<AppState>,
    Signed(uid, _): Signed,
    Path(id): Path<String>,
    q: Query,
) -> AppResult<axum::Json<Value>> {
    let id = validate::id_str(&id)?;
    let keep = q.get("tasks") != Some("delete");
    tx(&state, move |c| store::delete_list(c, &uid, id, keep)).await?;
    Ok(axum::Json(json!({ "success": true })))
}

async fn reorder_lists(State(state): State<AppState>, Signed(uid, _): Signed, body: JsonBody) -> AppResult<axum::Json<Value>> {
    tx(&state, move |c| store::reorder(c, &uid, body.get("ids"), "lists")).await?;
    Ok(axum::Json(json!({ "success": true })))
}

/// A changed group is answered with every list, since the change can move lists in and out of groups.
async fn create_group(State(state): State<AppState>, Signed(uid, _): Signed, body: JsonBody) -> AppResult<Response> {
    let v = tx(&state, move |c| {
        let g = groups::create_group(c, &uid, body.obj())?;
        Ok(json!({ "group": g, "lists": store::lists(c, &uid)? }))
    })
    .await?;
    Ok((StatusCode::CREATED, axum::Json(v)).into_response())
}

async fn update_group(
    State(state): State<AppState>,
    Signed(uid, _): Signed,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<axum::Json<Value>> {
    let id = validate::id_str(&id)?;
    let v = tx(&state, move |c| {
        let g = groups::update_group(c, &uid, id, body.obj())?;
        Ok(json!({ "group": g, "lists": store::lists(c, &uid)? }))
    })
    .await?;
    Ok(axum::Json(v))
}

async fn delete_group(State(state): State<AppState>, Signed(uid, _): Signed, Path(id): Path<String>) -> AppResult<axum::Json<Value>> {
    let id = validate::id_str(&id)?;
    tx(&state, move |c| groups::delete_group(c, &uid, id)).await?;
    Ok(axum::Json(json!({ "success": true })))
}

async fn reorder_groups(State(state): State<AppState>, Signed(uid, _): Signed, body: JsonBody) -> AppResult<axum::Json<Value>> {
    tx(&state, move |c| store::reorder(c, &uid, body.get("ids"), "groups")).await?;
    Ok(axum::Json(json!({ "success": true })))
}

async fn tags(State(state): State<AppState>, Signed(uid, _): Signed) -> AppResult<axum::Json<Value>> {
    Ok(axum::Json(json!({ "tags": tx(&state, move |c| store::tags_of(c, &uid)).await? })))
}

async fn rename_tag(
    State(state): State<AppState>,
    Signed(uid, _): Signed,
    Path(tag): Path<String>,
    body: JsonBody,
) -> AppResult<axum::Json<Value>> {
    let to = body.get("name").filter(|v| !v.is_null()).cloned().unwrap_or(json!(""));
    Ok(axum::Json(json!({ "changed": tx(&state, move |c| store::rename_tag(c, &uid, &tag, Some(&to))).await? })))
}

async fn delete_tag(State(state): State<AppState>, Signed(uid, _): Signed, Path(tag): Path<String>) -> AppResult<axum::Json<Value>> {
    Ok(axum::Json(json!({ "changed": tx(&state, move |c| store::rename_tag(c, &uid, &tag, None)).await? })))
}

async fn prefs(State(state): State<AppState>, Signed(uid, _): Signed) -> AppResult<axum::Json<Value>> {
    Ok(axum::Json(json!({ "prefs": tx(&state, move |c| store::prefs(c, &uid)).await? })))
}

async fn set_prefs(State(state): State<AppState>, Signed(uid, _): Signed, body: JsonBody) -> AppResult<axum::Json<Value>> {
    Ok(axum::Json(json!({ "prefs": tx(&state, move |c| store::set_prefs(c, &uid, body.obj())).await? })))
}

/// The Admin console's line for Tick: `{ bytes, items, label }`.
pub async fn totals(state: &AppState) -> Value {
    let bytes = std::fs::metadata(db::path(&state.cfg)).map_or(0, |m| m.len());
    let items = state.tasks.call(|c| Ok(store::total_count(c))).await.unwrap_or(0);
    json!({ "bytes": bytes, "items": items, "label": "tasks" })
}

/// A short line for the launcher.
pub async fn summary(state: &AppState, uid: &str) -> String {
    let uid = uid.to_owned();
    let n = state.tasks.call(move |c| Ok(store::open_count(c, &uid))).await.unwrap_or(0);
    if n > 0 { format!("{n} open task{}", if n == 1 { "" } else { "s" }) } else { "Nothing to do".into() }
}

pub async fn delete_user(state: &AppState, uid: &str) {
    let uid = uid.to_owned();
    let r = state
        .tasks
        .tx(move |c| {
            store::delete_user(c, &uid)?;
            Ok(())
        })
        .await;
    if r.is_err() {
        tracing::error!("Tick couldn’t remove an account's tasks");
    }
}
