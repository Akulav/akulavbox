//! The AI connector's endpoints.
//!
//!   POST /mcp                      the Model Context Protocol (Streamable HTTP, stateless, JSON answers)
//!   GET  /api/connector/tools      the same tools over plain HTTP, for other AIs and scripts
//!   POST /api/connector/tools/{name}
//!   /api/connector/tokens          the account's connectors (the /connect page, signed in)
//!   /oauth/*, /.well-known/*       OAuth 2.1 with PKCE and client registration, so an AI app can be
//!                                  connected with only the /mcp address (Claude's "custom connector")
//!
//! Every call carries `Authorization: Bearer akb_…`: a token made in /connect, or one an AI app got
//! through OAuth. Its scopes say, per app, 'read' or 'write'; the tools are in `tools`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde_json::{Value, json};

use super::tokens::{self, Verified};
use super::tools::{self, ToolError};
use crate::apps::APPS;
use crate::auth::User;
use crate::error::{AppError, AppResult};
use crate::http::{Ctx, JsonBody, Query};
use crate::state::AppState;

const PROTOCOLS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const INSTRUCTIONS: &str = "AkulavBox is a self-hosted personal cloud. Its apps: Trove (files, photos, music, videos, books) and Tick (to-dos). Call akulavbox_account first to see which apps this connector may use and whether it may change things. Tools are named after their app (trove_, tick_). Dates are YYYY-MM-DD. Ask before deleting anything.";
const BODY_LIMIT: usize = 8 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/mcp", post(mcp).get(no_stream).delete(no_sessions))
        .route("/api/connector/tools", get(list_tools))
        .route("/api/connector/tools/{name}", post(call_tool))
        .route("/api/connector/tokens", get(my_tokens).post(create_token))
        .route("/api/connector/tokens/{id}", patch(update_token).delete(revoke_token))
        .route("/.well-known/oauth-protected-resource", get(resource_meta))
        .route("/.well-known/oauth-protected-resource/mcp", get(resource_meta))
        .route("/.well-known/oauth-authorization-server", get(server_meta))
        .route("/.well-known/oauth-authorization-server/mcp", get(server_meta))
        .route("/.well-known/openid-configuration", get(server_meta))
        .route("/oauth/register", post(register))
        .route("/api/oauth/request", get(oauth_request))
        .route("/api/oauth/apps", get(oauth_apps))
        .route("/api/oauth/approve", post(approve))
        .route("/oauth/token", post(token))
        .route("/oauth/revoke", post(revoke))
}

// ---------- open to any origin ----------

/// AI apps may run in a browser (an MCP inspector): the connector's endpoints answer any origin. They
/// take bearer tokens only, never cookies, so this opens nothing else. Runs outside the server's own
/// CORS layer, which only knows the configured origins.
pub async fn open_cors(req: Request, next: Next) -> Response {
    let path = req.uri().path();
    let open = path == "/mcp"
        || path.starts_with("/.well-known/")
        || path.starts_with("/api/connector/tools")
        || matches!(path, "/oauth/token" | "/oauth/register" | "/oauth/revoke");
    if !open {
        return next.run(req).await;
    }
    let mut res = if req.method() == Method::OPTIONS {
        let mut res = StatusCode::NO_CONTENT.into_response();
        let h = res.headers_mut();
        h.insert("access-control-allow-methods", HeaderValue::from_static("GET, POST, DELETE, OPTIONS"));
        h.insert(
            "access-control-allow-headers",
            HeaderValue::from_static("Authorization, Content-Type, Accept, Mcp-Protocol-Version, Mcp-Session-Id, Last-Event-ID"),
        );
        h.insert("access-control-max-age", HeaderValue::from_static("86400"));
        res
    } else {
        next.run(req).await
    };
    let h = res.headers_mut();
    h.insert("access-control-allow-origin", HeaderValue::from_static("*"));
    h.insert("access-control-expose-headers", HeaderValue::from_static("WWW-Authenticate, Mcp-Session-Id, Mcp-Protocol-Version"));
    res
}

// ---------- tokens on requests ----------

fn base_url(state: &AppState, ctx: &Ctx) -> String {
    ctx.base_url(&state.cfg.public_url)
}

/// The connector token of a request, or None.
async fn bearer(state: &AppState, headers: &HeaderMap) -> AppResult<Option<Verified>> {
    let Some(t) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
        .map(|t| t.trim().to_owned())
    else {
        return Ok(None);
    };
    let st = state.clone();
    state.db.call(move |c| tokens::verify(c, &st.touches, &t)).await
}

fn unauthorized(state: &AppState, ctx: &Ctx, why: Option<&str>) -> Response {
    let why = why.unwrap_or("A connector token is needed: make one at /connect, or connect the AI app with OAuth.");
    let mut challenge = format!("Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource\"", base_url(state, ctx));
    if why.contains("expired") {
        challenge.push_str(", error=\"invalid_token\"");
    }
    let mut res = (StatusCode::UNAUTHORIZED, Json(json!({ "error": why }))).into_response();
    if let Ok(v) = HeaderValue::from_str(&challenge) {
        res.headers_mut().insert(header::WWW_AUTHENTICATE, v);
    }
    res
}

async fn authorized(state: &AppState, ctx: &Ctx, headers: &HeaderMap) -> Result<Verified, Response> {
    match bearer(state, headers).await {
        Ok(Some(t)) => Ok(t),
        Ok(None) => {
            let why = headers.contains_key(header::AUTHORIZATION).then_some("This connector token is wrong, revoked or expired.");
            Err(unauthorized(state, ctx, why))
        }
        Err(e) => Err(e.into_response()),
    }
}

/// A busy AI makes many calls; this keeps a runaway one from hogging the server (per token, a minute).
struct Rate {
    window: Duration,
    max: u32,
    hits: Mutex<HashMap<String, (Instant, u32)>>,
}

impl Rate {
    fn new(window: Duration, max: u32) -> Self {
        Self { window, max, hits: Mutex::new(HashMap::new()) }
    }
    fn limited(&self, key: &str) -> bool {
        let mut hits = self.hits.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if hits.len() > 5000 {
            hits.retain(|_, (start, _)| start.elapsed() <= self.window);
        }
        let h = hits.entry(key.to_owned()).or_insert((Instant::now(), 0));
        if h.0.elapsed() > self.window {
            *h = (Instant::now(), 0);
        }
        h.1 += 1;
        h.1 > self.max
    }
}

static CALLS: LazyLock<Rate> = LazyLock::new(|| Rate::new(Duration::from_secs(60), 240));
static REGISTRATIONS: LazyLock<Rate> = LazyLock::new(|| Rate::new(Duration::from_secs(3600), 20));

fn slow_down(body: Value) -> Response {
    let mut res = (StatusCode::TOO_MANY_REQUESTS, Json(body)).into_response();
    res.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from_static("30"));
    res
}

// ---------- MCP ----------

fn reply(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn fail(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// A tool's answer as MCP content: an image or a text beside the other fields, else the JSON itself.
fn as_content(result: Value) -> Value {
    if let Value::Object(mut o) = result {
        if let Some(image) = o.remove("image").filter(|i| i.is_object()) {
            return json!({ "content": [
                { "type": "image", "data": image["data"], "mimeType": image["mimeType"] },
                { "type": "text", "text": pretty(&Value::Object(o)) },
            ] });
        }
        if let Some(Value::String(text)) = o.get("text").cloned() {
            o.remove("text");
            return json!({ "content": [{ "type": "text", "text": pretty(&Value::Object(o)) }, { "type": "text", "text": text }] });
        }
        let v = Value::Object(o);
        return json!({ "content": [{ "type": "text", "text": pretty(&v) }], "structuredContent": v });
    }
    let v = if result.is_null() { json!({ "success": true }) } else { result };
    json!({ "content": [{ "type": "text", "text": pretty(&v) }] })
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

fn error_content(e: &ToolError) -> Value {
    let text = if e.internal { "Something went wrong on the server. Try again." } else { e.message.as_str() };
    json!({ "content": [{ "type": "text", "text": text }], "isError": true })
}

/// One JSON-RPC message; None for a notification (nothing to answer).
async fn rpc(state: &AppState, t: &Verified, msg: &Value) -> Option<Value> {
    let method = msg["method"].as_str();
    if msg["jsonrpc"] != "2.0" || method.is_none() {
        return Some(fail(msg.get("id").unwrap_or(&Value::Null), -32600, "Invalid request"));
    }
    // notifications/initialized, cancelled, …
    let id = msg.get("id")?;
    let params = &msg["params"];
    Some(match method.unwrap_or("") {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().filter(|v| PROTOCOLS.contains(v)).unwrap_or(PROTOCOLS[1]);
            reply(
                id,
                json!({
                    "protocolVersion": asked,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "akulavbox", "title": "AkulavBox", "version": crate::config::VERSION },
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => reply(id, json!({})),
        "tools/list" => reply(id, json!({ "tools": tools::for_token(t).map(tools::describe).collect::<Vec<_>>() })),
        "tools/call" => match params["name"].as_str() {
            None => fail(id, -32602, "params.name is required"),
            Some(name) => {
                let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                match tools::run(state, t, name, args).await {
                    Ok(v) => reply(id, as_content(v)),
                    Err(e) => reply(id, error_content(&e)),
                }
            }
        },
        "resources/list" => reply(id, json!({ "resources": [] })),
        "prompts/list" => reply(id, json!({ "prompts": [] })),
        other => fail(id, -32601, &format!("Method not found: {other}")),
    })
}

fn rpc_answer(out: Option<Value>) -> Response {
    match out {
        Some(v) => Json(v).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

// Any origin may call it (browser-based MCP clients): every call needs a bearer token, which a web page
// can't borrow from the browser the way it could a cookie, so DNS rebinding gains nothing.
async fn mcp(State(state): State<AppState>, ctx: Ctx, headers: HeaderMap, body: JsonBody<BODY_LIMIT>) -> Response {
    let t = match authorized(&state, &ctx, &headers).await {
        Ok(t) => t,
        Err(res) => return res,
    };
    if CALLS.limited(&t.id) {
        return slow_down(fail(&Value::Null, -32000, "Too many requests. Slow down a little."));
    }
    match &body.0 {
        Value::Array(batch) => {
            if batch.len() > 50 {
                return (StatusCode::BAD_REQUEST, Json(fail(&Value::Null, -32600, "Too many messages in one batch."))).into_response();
            }
            let answers = futures_util::future::join_all(batch.iter().map(|m| rpc(&state, &t, m))).await;
            let out: Vec<Value> = answers.into_iter().flatten().collect();
            rpc_answer((!out.is_empty()).then(|| Value::Array(out)))
        }
        msg => rpc_answer(rpc(&state, &t, msg).await),
    }
}

/// No server-sent stream and no sessions: every answer comes back on its own POST.
async fn no_stream() -> Response {
    let mut res = (
        StatusCode::METHOD_NOT_ALLOWED,
        Json(json!({ "error": "Use POST: this server answers every message directly, without a stream." })),
    )
        .into_response();
    res.headers_mut().insert(header::ALLOW, HeaderValue::from_static("POST"));
    res
}

async fn no_sessions() -> Response {
    let mut res = (StatusCode::METHOD_NOT_ALLOWED, Json(json!({ "error": "There are no sessions to end." }))).into_response();
    res.headers_mut().insert(header::ALLOW, HeaderValue::from_static("POST"));
    res
}

// ---------- the same tools over plain HTTP ----------

async fn list_tools(State(state): State<AppState>, ctx: Ctx, headers: HeaderMap) -> Response {
    match authorized(&state, &ctx, &headers).await {
        Ok(t) => {
            let list: Vec<Value> = tools::for_token(&t).map(tools::describe).collect();
            Json(json!({ "account": t.user.username, "connector": t.name, "tools": list })).into_response()
        }
        Err(res) => res,
    }
}

async fn call_tool(
    State(state): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(name): Path<String>,
    body: JsonBody<BODY_LIMIT>,
) -> Response {
    let t = match authorized(&state, &ctx, &headers).await {
        Ok(t) => t,
        Err(res) => return res,
    };
    if CALLS.limited(&t.id) {
        return slow_down(json!({ "error": "Too many requests. Slow down a little." }));
    }
    match tools::run(&state, &t, &name, body.0).await {
        Ok(v) => Json(json!({ "result": v })).into_response(),
        Err(e) if e.internal => AppError::internal().into_response(),
        Err(e) => (tools::status_of(&e), Json(json!({ "error": e.message }))).into_response(),
    }
}

// ---------- the account's connectors (/connect) ----------

fn apps_for() -> Vec<Value> {
    APPS.iter()
        .map(|a| {
            let list: Vec<Value> = tools::all()
                .iter()
                .filter(|t| t.app == Some(a.id))
                .map(|t| json!({ "name": t.name, "title": t.title, "write": t.write, "destructive": t.destructive }))
                .collect();
            json!({ "id": a.id, "name": a.name, "color": a.color, "tagline": a.short, "enabled": true, "tools": list })
        })
        .collect()
}

async fn my_tokens(State(state): State<AppState>, User(u): User, ctx: Ctx) -> AppResult<Json<Value>> {
    let id = u.id.clone();
    let list = state.db.call(move |c| tokens::list(c, &id)).await?;
    let base = base_url(&state, &ctx);
    Ok(Json(json!({ "tokens": list, "apps": apps_for(), "mcp_url": format!("{base}/mcp"), "base_url": base })))
}

async fn create_token(State(state): State<AppState>, User(u): User, ctx: Ctx, body: JsonBody) -> AppResult<Json<Value>> {
    let days = body.get("days").filter(|d| !d.is_null() && **d != "").map(|d| crate::js::num(Some(d)).floor());
    if days.is_some_and(|d| !(1.0..=3650.0).contains(&d)) {
        return Err(AppError::bad("Pick how long it lasts: 1 to 3650 days, or never."));
    }
    let scopes = tokens::clean_scopes(body.get("scopes"));
    let name = crate::js::string(body.get("name"));
    let id = u.id.clone();
    let r = state.db.call(move |c| tokens::create(c, &id, &name, &scopes, days, None)).await?;
    crate::activity::log_async(
        &state,
        ctx.who(&u),
        "account.connector_created",
        r.row["name"].as_str().map(str::to_owned),
        scopes_text(&r.row),
    )
    .await;
    Ok(Json(json!({ "token": r.token, "connector": r.row })))
}

/// A connector row's scopes as the log shows them ("box:read tasks:write").
fn scopes_text(row: &Value) -> Option<String> {
    Some(tokens::scopes_to_string(&tokens::clean_scopes(row.get("scopes"))))
}

async fn update_token(
    State(state): State<AppState>,
    User(u): User,
    ctx: Ctx,
    Path(id): Path<String>,
    body: JsonBody,
) -> AppResult<Json<Value>> {
    let user = u.id.clone();
    let b = body.0.clone();
    let r = state
        .db
        .call(move |c| tokens::update(c, &user, &id, b.get("name"), b.get("scopes")))
        .await?
        .ok_or_else(|| AppError::not_found("Connector not found"))?;
    crate::activity::log_async(&state, ctx.who(&u), "account.connector_changed", r["name"].as_str().map(str::to_owned), scopes_text(&r))
        .await;
    Ok(Json(json!({ "connector": r })))
}

async fn revoke_token(State(state): State<AppState>, User(u): User, ctx: Ctx, Path(id): Path<String>) -> AppResult<Json<Value>> {
    let user = u.id.clone();
    let name = state
        .db
        .call(move |c| {
            let row = tokens::list(c, &user)?.into_iter().find(|x| x["id"].as_str() == Some(id.as_str()));
            Ok(match row {
                Some(row) if tokens::revoke(c, &user, &id)? => Some(crate::js::string(row.get("name"))),
                _ => None,
            })
        })
        .await?
        .ok_or_else(|| AppError::not_found("Connector not found"))?;
    crate::activity::log_async(&state, ctx.who(&u), "account.connector_revoked", Some(name), None).await;
    Ok(Json(json!({ "success": true })))
}

// ---------- OAuth: discovery ----------

fn scopes_supported() -> Vec<String> {
    APPS.iter().flat_map(|a| [format!("{}:read", a.id), format!("{}:write", a.id)]).collect()
}

async fn resource_meta(State(state): State<AppState>, ctx: Ctx) -> Json<Value> {
    let b = base_url(&state, &ctx);
    Json(json!({
        "resource": format!("{b}/mcp"),
        "authorization_servers": [b],
        "scopes_supported": scopes_supported(),
        "bearer_methods_supported": ["header"],
        "resource_name": "AkulavBox",
        "resource_documentation": format!("{b}/connect"),
    }))
}

async fn server_meta(State(state): State<AppState>, ctx: Ctx) -> Json<Value> {
    let b = base_url(&state, &ctx);
    Json(json!({
        "issuer": b,
        "authorization_endpoint": format!("{b}/oauth/authorize"),
        "token_endpoint": format!("{b}/oauth/token"),
        "registration_endpoint": format!("{b}/oauth/register"),
        "revocation_endpoint": format!("{b}/oauth/revoke"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": ["none"],
        "revocation_endpoint_auth_methods_supported": ["none"],
        "scopes_supported": scopes_supported(),
        "service_documentation": format!("{b}/connect"),
    }))
}

// ---------- OAuth: an AI app registers itself (RFC 7591) ----------

const BAD_SCHEMES: &[&str] = &["javascript", "data", "file", "vbscript", "blob", "about"];

/// Where an AI app may ask to come back to: https, http on this computer, or an app's own scheme.
fn valid_redirect(uri: &str) -> bool {
    if uri.len() > 500 {
        return false;
    }
    let Ok(u) = url::Url::parse(uri) else { return false };
    if BAD_SCHEMES.contains(&u.scheme()) || u.fragment().is_some_and(|f| !f.is_empty()) {
        return false;
    }
    match u.scheme() {
        "https" => true,
        "http" => matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")),
        _ => true, // an app's own scheme (claude://…)
    }
}

fn oauth_error(status: StatusCode, error: &str, description: &str) -> Response {
    let mut res = (status, Json(json!({ "error": error, "error_description": description }))).into_response();
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

async fn register(State(state): State<AppState>, ctx: Ctx, body: JsonBody) -> AppResult<Response> {
    if REGISTRATIONS.limited(&ctx.ip) {
        return Ok(oauth_error(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_requests",
            "Too many registrations from this address. Try again later.",
        ));
    }
    let uris: Vec<Value> =
        body.get("redirect_uris").and_then(Value::as_array).map(|a| a.iter().take(10).cloned().collect()).unwrap_or_default();
    let valid = !uris.is_empty() && uris.iter().all(|u| u.as_str().is_some_and(valid_redirect));
    let name: String =
        crate::js::string(body.get("client_name").filter(|v| crate::js::truthy(Some(v)))).chars().filter(|c| (*c as u32) >= 0x20).collect();
    let name = crate::util::take_chars(name.trim(), 80);
    let name = if name.is_empty() { "AI app".to_owned() } else { name };
    let id = format!("akc_{}", crate::util::b64url(&crate::util::random_bytes::<16>()));
    let (cid, cname, curis) = (id.clone(), name.clone(), json!(uris).to_string());
    let full = state
        .db
        .call(move |c| {
            if crate::db::scalar::<i64>(c, "SELECT COUNT(*) FROM oauth_clients", [])?.unwrap_or(0) >= 1000 {
                return Ok(true);
            }
            if valid {
                c.execute("INSERT INTO oauth_clients (id, name, redirect_uris) VALUES (?, ?, ?)", [&cid, &cname, &curis])?;
            }
            Ok(false)
        })
        .await?;
    if full {
        return Ok(oauth_error(StatusCode::BAD_REQUEST, "invalid_client_metadata", "This server has too many registered apps."));
    }
    if !valid {
        return Ok(oauth_error(
            StatusCode::BAD_REQUEST,
            "invalid_redirect_uri",
            "redirect_uris must be https addresses (or http on localhost, or an app’s own scheme).",
        ));
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "client_id": id, "client_name": name, "redirect_uris": uris, "client_id_issued_at": crate::util::now_secs(),
            "token_endpoint_auth_method": "none", "grant_types": ["authorization_code", "refresh_token"], "response_types": ["code"],
        })),
    )
        .into_response())
}

// ---------- OAuth: the person approves (the page /oauth/authorize is a hub page) ----------

struct Checked {
    client_id: String,
    client_name: String,
    scopes: tokens::Scopes,
}

/// Checks an authorization request (the query of /oauth/authorize, or the approval's body).
async fn check_request(state: &AppState, q: &Value) -> AppResult<Result<Checked, &'static str>> {
    let client_id = crate::js::string(q.get("client_id"));
    let client = if client_id.is_empty() {
        None
    } else {
        state.db.call(move |c| Ok(crate::db::one(c, "SELECT * FROM oauth_clients WHERE id = ?", [&client_id])?)).await?
    };
    let Some(client) = client else { return Ok(Err("This app isn’t registered with this server. Connect it again from the AI app.")) };
    let uris: Vec<String> = serde_json::from_str(client["redirect_uris"].as_str().unwrap_or("[]")).unwrap_or_default();
    let redirect = q["redirect_uri"].as_str().unwrap_or("");
    if !uris.iter().any(|u| u == redirect) {
        return Ok(Err("The app asked to come back to an address it didn’t register."));
    }
    if q["response_type"] != "code" {
        return Ok(Err("Only the authorization code flow is supported."));
    }
    if !crate::js::truthy(q.get("code_challenge")) || q["code_challenge_method"] != "S256" {
        return Ok(Err("The app must use PKCE (S256)."));
    }
    Ok(Ok(Checked {
        client_id: crate::js::string(client.get("id")),
        client_name: crate::js::string(client.get("name")),
        scopes: tokens::scopes_from_string(&crate::js::string(q.get("scope"))),
    }))
}

/// The address with these query parameters set (empty ones left out).
fn with_params(uri: &str, params: &[(&str, String)]) -> String {
    let Ok(mut u) = url::Url::parse(uri) else { return uri.to_owned() };
    let keep: Vec<(String, String)> =
        u.query_pairs().filter(|(k, _)| !params.iter().any(|(p, _)| p == k)).map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    {
        let mut q = u.query_pairs_mut();
        q.clear();
        q.extend_pairs(keep);
        q.extend_pairs(params.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (*k, v.as_str())));
    }
    if u.query() == Some("") {
        u.set_query(None);
    }
    u.to_string()
}

/// What the page shows: the app's name and where it goes back to (public: no account involved).
async fn oauth_request(State(state): State<AppState>, q: Query) -> AppResult<Json<Value>> {
    let query = json!(q.0);
    let c = check_request(&state, &query).await?.map_err(AppError::bad)?;
    let redirect = query["redirect_uri"].as_str().unwrap_or("");
    let goes_to = url::Url::parse(redirect).map_or_else(
        |_| String::new(),
        |u| {
            let host = &u[url::Position::BeforeHost..url::Position::AfterPort];
            if host.is_empty() { format!("{}:", u.scheme()) } else { host.to_owned() }
        },
    );
    Ok(Json(json!({ "client": { "name": c.client_name, "goes_to": goes_to }, "scopes": tokens::scopes_json(&c.scopes) })))
}

async fn oauth_apps(User(_): User) -> Json<Value> {
    Json(json!({ "apps": apps_for() }))
}

async fn approve(State(state): State<AppState>, User(u): User, ctx: Ctx, body: JsonBody) -> AppResult<Json<Value>> {
    let b = body.0;
    let c = check_request(&state, &b).await?.map_err(AppError::bad)?;
    let redirect = crate::js::string(b.get("redirect_uri"));
    let st = crate::js::string(b.get("state"));
    if crate::js::truthy(b.get("deny")) {
        let to = with_params(
            &redirect,
            &[("error", "access_denied".into()), ("error_description", "The person declined.".into()), ("state", st)],
        );
        return Ok(Json(json!({ "redirect": to })));
    }
    let scopes = tokens::clean_scopes(b.get("scopes"));
    if scopes.is_empty() {
        return Err(AppError::bad("Give the app access to at least one app, or decline."));
    }
    let code = crate::util::b64url(&crate::util::random_bytes::<32>());
    let (hash, client, user, uri, challenge, scopes_json) = (
        tokens::sha(&code),
        c.client_id.clone(),
        u.id.clone(),
        redirect.clone(),
        crate::js::string(b.get("code_challenge")),
        tokens::scopes_json(&scopes).to_string(),
    );
    state
        .db
        .call(move |c| {
            c.execute(
                "INSERT INTO oauth_codes (code_hash, client_id, user_id, redirect_uri, challenge, scopes, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
                rusqlite::params![hash, client, user, uri, challenge, scopes_json, crate::util::now_ms() + 10 * 60_000],
            )?;
            Ok(())
        })
        .await?;
    crate::activity::log_async(
        &state,
        ctx.who(&u),
        "account.connector_authorized",
        Some(c.client_name),
        Some(tokens::scopes_to_string(&scopes)),
    )
    .await;
    let to = with_params(&redirect, &[("code", code), ("state", st), ("iss", base_url(&state, &ctx))]);
    Ok(Json(json!({ "redirect": to })))
}

// ---------- OAuth: codes and refresh tokens become access tokens ----------

enum Grant {
    Issued { token: String, refresh: String, expires_in: i64, scopes: tokens::Scopes },
    Refused(&'static str, &'static str),
}

async fn token(State(state): State<AppState>, body: JsonBody) -> AppResult<Response> {
    let b = body.0;
    let grant = match b["grant_type"].as_str() {
        Some("authorization_code") => {
            let code = crate::js::string(b.get("code"));
            let client_id = b["client_id"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
            let redirect = b.get("redirect_uri").cloned();
            let verifier = crate::js::string(b.get("code_verifier"));
            state.db.call(move |c| exchange_code(c, &code, client_id.as_deref(), redirect.as_ref(), &verifier)).await?
        }
        Some("refresh_token") => {
            let refresh = crate::js::string(b.get("refresh_token"));
            let client_id = b["client_id"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
            match state.db.call(move |c| tokens::refresh(c, &refresh, client_id.as_deref())).await? {
                Some(t) => Grant::Issued { token: t.token, refresh: t.refresh, expires_in: tokens::ACCESS_TTL, scopes: t.scopes },
                None => Grant::Refused("invalid_grant", "The refresh token is wrong, revoked or expired. Connect the app again."),
            }
        }
        _ => Grant::Refused("unsupported_grant_type", "Use authorization_code or refresh_token."),
    };
    let mut res = match grant {
        Grant::Issued { token, refresh, expires_in, scopes } => Json(json!({
            "access_token": token, "token_type": "Bearer", "expires_in": expires_in,
            "refresh_token": refresh, "scope": tokens::scopes_to_string(&scopes),
        }))
        .into_response(),
        Grant::Refused(error, why) => oauth_error(StatusCode::BAD_REQUEST, error, why),
    };
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    Ok(res)
}

/// An authorization code (used once) for an access and refresh token, after checking PKCE.
fn exchange_code(
    c: &rusqlite::Connection,
    code: &str,
    client_id: Option<&str>,
    redirect: Option<&Value>,
    verifier: &str,
) -> AppResult<Grant> {
    use base64::Engine;
    let row = if code.is_empty() { None } else { crate::db::one(c, "SELECT * FROM oauth_codes WHERE code_hash = ?", [tokens::sha(code)])? };
    let Some(row) = row else { return Ok(Grant::Refused("invalid_grant", "The code is wrong, used or expired.")) };
    // one use only
    c.execute("DELETE FROM oauth_codes WHERE code_hash = ?", [row["code_hash"].as_str()])?;
    if row["expires_at"].as_i64().unwrap_or(0) < crate::util::now_ms() {
        return Ok(Grant::Refused("invalid_grant", "The code is wrong, used or expired."));
    }
    let row_client = row["client_id"].as_str().unwrap_or("");
    if client_id.is_some_and(|id| id != row_client) || redirect.and_then(Value::as_str) != row["redirect_uri"].as_str() {
        return Ok(Grant::Refused("invalid_grant", "The code was given to another app or address."));
    }
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(<sha2::Sha256 as sha2::Digest>::digest(verifier.as_bytes()));
    if !(43..=128).contains(&verifier.len()) || row["challenge"].as_str() != Some(challenge.as_str()) {
        return Ok(Grant::Refused("invalid_grant", "The PKCE code verifier doesn’t match."));
    }
    let client = crate::db::one(c, "SELECT * FROM oauth_clients WHERE id = ?", [row_client])?;
    let user = row["user_id"].as_str().unwrap_or("");
    let user_exists = crate::db::scalar::<i64>(c, "SELECT 1 FROM users WHERE id = ?", [user])?.is_some();
    let Some(client) = client.filter(|_| user_exists) else {
        return Ok(Grant::Refused("invalid_grant", "The app or the account no longer exists."));
    };
    let scopes = tokens::clean_scopes(serde_json::from_str::<Value>(row["scopes"].as_str().unwrap_or("{}")).ok().as_ref());
    let t = match tokens::create(c, user, client["name"].as_str().unwrap_or(""), &scopes, None, Some(row_client)) {
        Ok(t) => t,
        Err(e) if e.status == StatusCode::BAD_REQUEST => {
            // the message is for the person; OAuth wants a code
            tracing::info!("OAuth token refused: {}", e.message);
            return Ok(Grant::Refused("invalid_request", "The account can’t have more connectors. Revoke one you no longer use."));
        }
        Err(e) => return Err(e),
    };
    c.execute("UPDATE oauth_clients SET last_used_at = datetime('now') WHERE id = ?", [row_client])?;
    Ok(Grant::Issued {
        token: t.token,
        refresh: t.refresh.unwrap_or_default(),
        expires_in: t.expires_in.unwrap_or(tokens::ACCESS_TTL),
        scopes,
    })
}

/// RFC 7009: the same answer whether or not the token existed.
async fn revoke(State(state): State<AppState>, body: JsonBody) -> AppResult<Json<Value>> {
    if let Some(t) = body.get("token").and_then(Value::as_str).map(str::to_owned) {
        state.db.call(move |c| tokens::revoke_token(c, &t)).await?;
    }
    Ok(Json(json!({})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects() {
        assert!(valid_redirect("https://claude.ai/api/mcp/auth_callback"));
        assert!(valid_redirect("http://localhost:6274/cb"));
        assert!(valid_redirect("http://[::1]/cb"));
        assert!(valid_redirect("claude://callback"));
        assert!(!valid_redirect("http://evil.example/cb"));
        assert!(!valid_redirect("javascript:alert(1)"));
        assert!(!valid_redirect("https://x.example/cb#frag"));
        assert!(!valid_redirect("not a url"));
    }

    #[test]
    fn params_are_set_once() {
        let u = with_params("https://a.example/cb?state=old&x=1", &[("code", "c".into()), ("state", "s".into()), ("iss", String::new())]);
        assert_eq!(u, "https://a.example/cb?x=1&code=c&state=s");
    }

    #[test]
    fn content_shapes() {
        let v = as_content(json!({ "id": 1, "text": "hello" }));
        assert_eq!(v["content"][1]["text"], "hello");
        let v = as_content(json!({ "a": 1 }));
        assert_eq!(v["structuredContent"]["a"], 1);
        let v = as_content(Value::Null);
        assert!(v["content"][0]["text"].as_str().unwrap().contains("success"));
    }
}
