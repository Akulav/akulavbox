//! The AI connector's tools: what an AI app may do in each app of an AkulavBox account.
//!
//! Every app lists its own tools (`trove::connector`, `tasks::connector`); the account overview and the
//! change log are here. Tools reuse the apps' own routes: `Ctx::call` sends a request through the
//! finished router in the process, signed in as the account with a two-minute token that never leaves
//! the server, so every check (ownership, quotas, validation) stays where it is.
//!
//! A tool is offered when the token has its app's scope ('read', or 'write' for tools that change
//! something).

use std::future::Future;
use std::pin::Pin;
use std::sync::LazyLock;

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use bytes::Bytes;
use serde_json::{Map, Value, json};
use tower::ServiceExt;

use crate::apps::{self, APPS};
use crate::auth::Account;
use crate::connector::tokens::{self, Scopes, Verified};
use crate::state::AppState;

/// A failure the AI should read (the app's own message), or an unexpected one (logged, plain message).
#[derive(Debug)]
pub struct ToolError {
    pub message: String,
    pub internal: bool,
}

impl ToolError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), internal: false }
    }
}

impl From<rusqlite::Error> for ToolError {
    fn from(e: rusqlite::Error) -> Self {
        tracing::error!("connector tool failed: {e}");
        Self { message: "Something went wrong on the server. Try again.".into(), internal: true }
    }
}

impl From<crate::error::AppError> for ToolError {
    fn from(e: crate::error::AppError) -> Self {
        Self { internal: e.status.is_server_error(), message: e.message }
    }
}

pub type ToolResult = Result<Value, ToolError>;
pub type ToolFuture = Pin<Box<dyn Future<Output = ToolResult> + Send>>;

pub struct Tool {
    pub name: &'static str,
    /// None: the account's own tools, always offered.
    pub app: Option<&'static str>,
    pub write: bool,
    pub destructive: bool,
    pub title: &'static str,
    pub description: &'static str,
    /// JSON Schema properties of the arguments.
    pub input: fn() -> Value,
    pub required: &'static [&'static str],
    pub run: fn(Ctx, Value) -> ToolFuture,
}

/// What a tool runs with: the account, its connector, and a way into the apps' routes.
#[derive(Clone)]
pub struct Ctx {
    pub state: AppState,
    pub user: Account,
    pub scopes: Scopes,
    pub name: String,
    via: String,
}

/// What a request into an app carries.
pub enum Payload {
    None,
    Json(Value),
    Raw { content_type: String, body: Vec<u8> },
}

const HOST: &str = "connector.akulavbox.internal";
/// The most a tool reads back from an app (file contents are capped lower by the tools).
const MAX_ANSWER: usize = 64 * 1024 * 1024;

impl Ctx {
    /// A request into the server as the account; the raw answer when it succeeded.
    pub async fn raw(&self, app: &str, method: Method, url: &str, payload: Payload) -> Result<(HeaderMap, Bytes), ToolError> {
        let router = self.state.router.get().ok_or_else(|| ToolError::new("The connector is not ready yet."))?.clone();
        let token = self.state.sign_short(&self.user);
        let mut req = Request::builder()
            .method(method)
            .uri(url)
            .header(header::HOST, HOST)
            .header(header::ORIGIN, format!("http://{HOST}"))
            .header(header::USER_AGENT, "AkulavBox AI connector")
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::COOKIE, format!("akb_session={token}"))
            // the change log (changes.rs) records what this request changes as done by the connector
            .header(crate::changes::VIA_HEADER, self.state.via.token(&self.via));
        // Tick's CSRF check wants its own header; Trove checks the origin
        if app == "tasks" {
            req = req.header("x-requested-with", "tasks");
        }
        let bytes: Vec<u8> = match payload {
            Payload::None => Vec::new(),
            Payload::Json(v) => {
                req = req.header(header::CONTENT_TYPE, "application/json");
                v.to_string().into_bytes()
            }
            Payload::Raw { content_type, body } => {
                req = req.header(header::CONTENT_TYPE, content_type);
                body
            }
        };
        // as a browser sends it: the change log reads bodies that say their length
        if !bytes.is_empty() {
            req = req.header(header::CONTENT_LENGTH, bytes.len());
        }
        let body = Body::from(bytes);
        let req = req.body(body).map_err(|_| ToolError::new("That address isn’t valid."))?;
        let res = router.oneshot(req).await.unwrap_or_else(|never| match never {});
        let status = res.status();
        let headers = res.headers().clone();
        let bytes =
            axum::body::to_bytes(res.into_body(), MAX_ANSWER).await.map_err(|_| ToolError::new("The app’s answer was too large."))?;
        if status.as_u16() >= 400 {
            let data: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let msg = data["error"].as_str().or_else(|| data["message"].as_str()).map(str::to_owned);
            return Err(ToolError::new(msg.unwrap_or_else(|| format!("The app answered {}.", status.as_u16()))));
        }
        if status.is_redirection() {
            return Err(ToolError::new("The app sent the request somewhere else (is it turned on for this account?)."));
        }
        Ok((headers, bytes))
    }

    /// A request into the server as the account; its JSON answer.
    pub async fn call(&self, app: &str, method: Method, url: &str, payload: Payload) -> ToolResult {
        let (_, bytes) = self.raw(app, method, url, payload).await?;
        Ok(if bytes.is_empty() { Value::Null } else { serde_json::from_slice(&bytes).unwrap_or(Value::Null) })
    }

    pub async fn get(&self, app: &str, url: &str) -> ToolResult {
        self.call(app, Method::GET, url, Payload::None).await
    }
}

// ---------- small helpers for the tools ----------

/// A trimmed string argument of at most `max` characters ('' when it isn't a string).
pub fn str_arg(v: Option<&Value>, max: usize) -> String {
    v.and_then(Value::as_str).map(|s| crate::util::take_chars(s.trim(), max)).unwrap_or_default()
}

/// A whole number argument within [min, max], or `def`.
pub fn int_arg(v: Option<&Value>, def: i64, min: i64, max: i64) -> i64 {
    let n = crate::js::num(v).floor();
    if n.is_finite() {
        // the cast saturates, and the clamp keeps it in range
        (n as i64).clamp(min, max)
    } else {
        def
    }
}

/// A required argument: an error the AI can read when it is missing.
pub fn need(v: String, what: &str) -> Result<String, ToolError> {
    if v.is_empty() { Err(ToolError::new(format!("{what} is required."))) } else { Ok(v) }
}

/// `[].concat(v || [])`: a list argument, or one value as a list.
pub fn list_arg(v: Option<&Value>) -> Vec<Value> {
    match v {
        Some(Value::Array(a)) => a.clone(),
        Some(v) if crate::js::truthy(Some(v)) => vec![v.clone()],
        _ => Vec::new(),
    }
}

static TEXT_EXT: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)\.(txt|md|markdown|csv|tsv|json|jsonc|xml|html?|css|js|mjs|cjs|ts|tsx|jsx|py|rb|go|rs|java|kt|c|h|cpp|hpp|cs|php|sh|ps1|bat|ya?ml|toml|ini|cfg|conf|env|log|sql|srt|vtt|tex|rtf|svg)$")
        .expect("valid regex")
});
static TEXT_MIME: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r"^text/|json|xml|javascript|yaml|csv|markdown").expect("valid regex"));
static IMAGE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^image/(png|jpe?g|gif|webp)$").expect("valid regex"));

pub fn is_text(name: &str, mime: &str) -> bool {
    TEXT_MIME.is_match(mime) || TEXT_EXT.is_match(name)
}

pub fn is_image(mime: &str) -> bool {
    IMAGE.is_match(mime)
}

/// Text, or an MCP image, or a note, from a file's bytes, as fields to merge into a tool's answer.
pub fn file_content(name: &str, mime: &str, bytes: &[u8]) -> Map<String, Value> {
    const MAX_TEXT: usize = 200_000;
    let mut out = Map::new();
    if is_text(name, mime) {
        let text = String::from_utf8_lossy(bytes);
        // characters as JavaScript counts them (UTF-16 units), so the cut and the count read the same
        let units = text.encode_utf16().count();
        let value = if units > MAX_TEXT {
            let cut = String::from_utf16_lossy(&text.encode_utf16().take(MAX_TEXT).collect::<Vec<_>>());
            format!(
                "{cut}\n\n[…cut: the file has {} characters; ask for less or read it in the app]",
                apps::group_thousands(i64::try_from(units).unwrap_or(i64::MAX))
            )
        } else {
            text.into_owned()
        };
        out.insert("text".into(), json!(value));
    } else if is_image(mime) && bytes.len() <= 4 * 1024 * 1024 {
        let mime = if mime == "image/jpg" { "image/jpeg" } else { mime };
        out.insert("image".into(), json!({ "data": crate::util::b64(bytes), "mimeType": mime }));
    } else {
        let size = apps::group_thousands(i64::try_from(bytes.len()).unwrap_or(i64::MAX));
        let kind = if mime.is_empty() { "binary" } else { mime };
        out.insert(
            "note".into(),
            json!(format!("“{name}” is a {kind} file of {size} bytes; only text files and images can be read here.")),
        );
    }
    out
}

/// A multipart/form-data body: text fields, then one file.
pub fn multipart(fields: &[(&str, String)], file: (&str, &str, &[u8])) -> Payload {
    let boundary = format!("----akbconnector{}", crate::util::random_hex(12));
    // quotes and line breaks can't appear in a part's header (the browser escapes them the same way)
    let quoted = |s: &str| s.replace('"', "%22").replace('\r', "%0D").replace('\n', "%0A");
    let mut body = Vec::new();
    for (k, v) in fields {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{v}\r\n", quoted(k)).as_bytes());
    }
    let (name, mime, data) = file;
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\nContent-Type: {mime}\r\n\r\n",
            quoted(name)
        )
        .as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    Payload::Raw { content_type: format!("multipart/form-data; boundary={boundary}"), body }
}

/// The arguments of a tool call, short enough for the log (file contents and long text are cut).
fn args_for_log(args: &Value) -> String {
    let mut out = Map::new();
    for (k, v) in args.as_object().into_iter().flatten().take(20) {
        let short = match v {
            Value::String(s) if s.chars().count() > 120 => json!(format!("{}…", crate::util::take_chars(s, 119))),
            Value::Array(a) => json!(format!("[{} items]", a.len())),
            Value::Object(_) => json!("{…}"),
            other => other.clone(),
        };
        out.insert(k.clone(), short);
    }
    Value::Object(out).to_string()
}

fn via_label(name: &str) -> String {
    format!("AI connector “{name}”")
}

// ---------- the account (always offered) ----------

fn app_ids_json() -> Value {
    json!(APPS.iter().map(|a| a.id).collect::<Vec<_>>())
}

fn account_tools() -> Vec<Tool> {
    vec![
        Tool {
            name: "akulavbox_account",
            app: None,
            write: false,
            destructive: false,
            title: "Account overview",
            description: "Who is signed in, which AkulavBox apps this connector may use (and whether it may change things in them), and the account’s storage. Call this first to see what is available.",
            input: || json!({}),
            required: &[],
            run: |ctx, _| Box::pin(account(ctx)),
        },
        Tool {
            name: "akulavbox_changes",
            app: None,
            write: false,
            destructive: false,
            title: "Change log",
            description: "The account’s log of changes, newest first: everything added, changed or deleted in the apps this connector may read, who did it (the account’s own pages, or an AI connector and which one), and every tool call that changed something. Use it to see what happened recently, or to check what an AI did. Continue with `before` (the `next` of the last answer).",
            input: || {
                json!({
                    "app": { "type": "string", "enum": app_ids_json(), "description": "Only this app (box = Trove, tasks = Tick)" },
                    "only_ai": { "type": "boolean", "description": "Only what AI connectors did" },
                    "search": { "type": "string", "description": "Text to look for in what changed" },
                    "before": { "type": "integer", "description": "Continue after this entry (the `next` of the last answer)" },
                    "limit": { "type": "integer", "description": "How many entries (1–200, default 50)" },
                })
            },
            required: &[],
            run: |ctx, a| Box::pin(changes(ctx, a)),
        },
        Tool {
            name: "akulavbox_devices",
            app: None,
            write: false,
            destructive: false,
            title: "Signed-in devices",
            description: "The phones and other devices signed in to the account with a native app (the iPhone app): name, platform, app version, when and from which address each was last used. Browser sessions aren’t listed. Use it to spot a device the person doesn’t recognise; signing one out is done in the app or at /profile.",
            input: || json!({}),
            required: &[],
            run: |ctx, _| Box::pin(devices(ctx)),
        },
    ]
}

async fn devices(ctx: Ctx) -> ToolResult {
    let id = ctx.user.id.clone();
    let list = ctx.state.db.call(move |c| Ok(crate::account::devices::of_user(c, &id)?)).await?;
    Ok(json!({ "devices": list }))
}

async fn account(ctx: Ctx) -> ToolResult {
    let id = ctx.user.id.clone();
    let space = ctx.state.db.call(move |c| Ok(apps::space(c, &id)?)).await?;
    let list: Vec<Value> = APPS
        .iter()
        .map(|a| json!({ "id": a.id, "name": a.name, "about": a.tagline, "access": tokens::level(&ctx.scopes, a.id).unwrap_or("none"), "running": true }))
        .collect();
    let storage = space.map(|s| {
        let by: Map<String, Value> = s.by_app.iter().map(|(a, b)| (a.name.to_owned(), json!(b))).collect();
        json!({ "used_bytes": s.used_bytes, "quota_bytes": s.quota_bytes, "free_bytes": s.free(), "by_app": by })
    });
    Ok(json!({
        "account": { "username": ctx.user.username, "role": ctx.user.role },
        "connector": ctx.name,
        "apps": list,
        "storage": storage,
    }))
}

async fn changes(ctx: Ctx, a: Value) -> ToolResult {
    // the apps whose changes this token may see: those it may read
    let mut ids: Vec<&str> = APPS.iter().map(|x| x.id).filter(|id| tokens::level(&ctx.scopes, id).is_some()).collect();
    if let Some(app) = a["app"].as_str() {
        ids.retain(|id| *id == app);
    }
    let query = crate::activity::Query {
        user_id: Some(ctx.user.id.clone()),
        actions: Some(ids.iter().flat_map(|id| [format!("change.{id}"), format!("connector.{id}")]).collect()),
        kind: crate::js::truthy(a.get("only_ai")).then(|| "ai".to_owned()),
        q: Some(str_arg(a.get("search"), 100)).filter(|s| !s.is_empty()),
        before: (!crate::js::nullish(a.get("before"))).then(|| int_arg(a.get("before"), 0, 1, i64::MAX)),
        limit: int_arg(a.get("limit"), 50, 1, 200),
    };
    let (items, next) = ctx.state.db.call(move |c| Ok(crate::activity::list(c, &query)?)).await?;
    let name = |id: &str| apps::by_id(id).map_or_else(|| id.to_owned(), |x| x.name.to_owned());
    let out: Vec<Value> = items
        .iter()
        .map(|e| {
            let action = e["action"].as_str().unwrap_or("");
            let (kind, app) = action.split_once('.').unwrap_or((action, ""));
            let target = e["target"].as_str().unwrap_or("");
            let tool = kind == "connector";
            let what = if tool {
                format!("Tool {target}")
            } else {
                // "Trove: Renamed …" → "Renamed …"
                target.split_once(": ").map_or(target, |(_, rest)| rest).to_owned()
            };
            let mut row = json!({ "id": e["id"], "at": e["at"], "app": name(app), "what": what, "by": e["via"].as_str().unwrap_or("the account’s own pages") });
            row[if tool { "arguments" } else { "request" }] = e["detail"].clone();
            row
        })
        .collect();
    Ok(json!({ "changes": out, "next": next, "kept_days": crate::activity::keep_days() }))
}

// ---------- the registry ----------

/// Every tool, the account's first, then each app's.
pub fn all() -> &'static [Tool] {
    static ALL: LazyLock<Vec<Tool>> = LazyLock::new(|| {
        let mut v = account_tools();
        v.extend(crate::trove::connector::tools());
        v.extend(crate::tasks::connector::tools());
        v
    });
    &ALL
}

/// May this token use the tool?
fn allowed(tool: &Tool, scopes: &Scopes) -> bool {
    match tool.app {
        None => true,
        Some(app) => match tokens::level(scopes, app) {
            None => false,
            Some(level) => !tool.write || level == "write",
        },
    }
}

pub fn for_token(t: &Verified) -> impl Iterator<Item = &'static Tool> {
    let scopes = t.scopes.clone();
    all().iter().filter(move |tool| allowed(tool, &scopes))
}

/// The tool as MCP lists it.
pub fn describe(t: &Tool) -> Value {
    let prefix = t.app.and_then(apps::by_id).map(|a| format!("[{}] ", a.name)).unwrap_or_default();
    let mut schema = json!({ "type": "object", "properties": (t.input)(), "additionalProperties": false });
    if !t.required.is_empty() {
        schema["required"] = json!(t.required);
    }
    json!({
        "name": t.name,
        "title": t.title,
        "description": format!("{prefix}{}", t.description),
        "inputSchema": schema,
        "annotations": { "title": t.title, "readOnlyHint": !t.write, "destructiveHint": t.destructive, "idempotentHint": !t.write, "openWorldHint": false },
    })
}

/// Run a tool for a token. A ToolError is for the AI to read.
pub async fn run(state: &AppState, t: &Verified, name: &str, args: Value) -> ToolResult {
    let tool = all().iter().find(|x| x.name == name).ok_or_else(|| ToolError::new(format!("There is no tool called {name}.")))?;
    if !allowed(tool, &t.scopes) {
        let app = tool.app.and_then(apps::by_id).map_or("this app", |a| a.name);
        return Err(ToolError::new(if tokens::level(&t.scopes, tool.app.unwrap_or("")).is_none() {
            format!("This connector has no access to {app}.")
        } else {
            format!("This connector may only read {app}, not change it.")
        }));
    }
    let via = via_label(&t.name);
    let ctx = Ctx { state: state.clone(), user: t.user.clone(), scopes: t.scopes.clone(), name: t.name.clone(), via: via.clone() };
    let input = if args.is_object() { args } else { json!({}) };
    if !tool.write {
        return (tool.run)(ctx, input).await;
    }
    // a tool that changes something is logged as one entry, beside the changes its requests make
    let detail = args_for_log(&input);
    let out = (tool.run)(ctx, input).await;
    let who = crate::activity::Who { id: Some(t.user.id.clone()), username: Some(t.user.username.clone()), ip: None };
    let action = format!("connector.{}", tool.app.unwrap_or("account"));
    let target = format!("{}{}", tool.name, if out.is_err() { " (failed)" } else { "" });
    let _ = state
        .db
        .call(move |c| {
            crate::activity::log(
                c,
                &who,
                &action,
                crate::activity::Entry { target: Some(&target), detail: Some(&detail), via: Some(&via) },
            );
            Ok(())
        })
        .await;
    out
}

/// The status an error of a plain-HTTP tool call answers with.
pub fn status_of(e: &ToolError) -> StatusCode {
    if e.internal { StatusCode::INTERNAL_SERVER_ERROR } else { StatusCode::BAD_REQUEST }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_are_cut_for_the_log() {
        let long = "x".repeat(300);
        let s = args_for_log(&json!({ "content": long, "ids": [1, 2, 3], "opts": { "a": 1 }, "n": 5 }));
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["content"].as_str().unwrap().chars().count(), 120);
        assert_eq!(v["ids"], "[3 items]");
        assert_eq!(v["opts"], "{…}");
        assert_eq!(v["n"], 5);
    }

    #[test]
    fn file_content_kinds() {
        assert_eq!(file_content("a.md", "", b"hi")["text"], "hi");
        assert!(file_content("a.png", "image/png", b"\x89PNG")["image"]["data"].is_string());
        assert!(file_content("a.bin", "application/octet-stream", &[0; 2000])["note"].as_str().unwrap().contains("2,000 bytes"));
    }

    #[test]
    fn tool_names_are_unique() {
        let mut names: Vec<_> = all().iter().map(|t| t.name).collect();
        names.sort_unstable();
        let n = names.len();
        names.dedup();
        assert_eq!(n, names.len());
    }

    #[test]
    fn ints_clamp() {
        assert_eq!(int_arg(Some(&json!("7")), 1, 1, 5), 5);
        assert_eq!(int_arg(None, 3, 1, 5), 3);
        assert_eq!(int_arg(Some(&json!(2.9)), 3, 1, 5), 2);
    }
}
