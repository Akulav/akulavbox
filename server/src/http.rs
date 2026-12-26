//! What every request goes through: who it comes from (the client address behind a trusted proxy,
//! HTTPS, the sign-in token), the baseline security headers, sliding sessions, gzip for large JSON
//! answers, and the change log. Plus the extractors the routes share.

use std::net::{IpAddr, SocketAddr};

use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, FromRequest, FromRequestParts, Request, State};
use axum::http::header::{self, HeaderMap, HeaderName, HeaderValue};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC};
use serde_json::{Map, Value};

use crate::auth::{self, TokenAuth};
use crate::error::AppError;
use crate::state::AppState;

/// encodeURIComponent's set.
pub const URI_COMPONENT: &AsciiSet =
    &NON_ALPHANUMERIC.remove(b'-').remove(b'_').remove(b'.').remove(b'!').remove(b'~').remove(b'*').remove(b'\'').remove(b'(').remove(b')');

pub fn encode_component(s: &str) -> String {
    percent_encoding::utf8_percent_encode(s, URI_COMPONENT).to_string()
}

/// Where a request comes from.
#[derive(Clone, Debug)]
pub struct Ctx {
    pub ip: String,
    pub https: bool,
    pub host: String,
    /// The sign-in token from the header or `?token=`.
    pub token: Option<String>,
}

impl FromRequestParts<AppState> for Ctx {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, Self::Rejection> {
        parts.extensions.get::<Ctx>().cloned().ok_or_else(AppError::internal)
    }
}

impl FromRequestParts<AppState> for TokenAuth {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, _: &AppState) -> Result<Self, Self::Rejection> {
        Ok(parts.extensions.get::<TokenAuth>().cloned().unwrap_or(TokenAuth::None))
    }
}

impl Ctx {
    /// The activity log's "who", for a signed-in account.
    pub fn who(&self, a: &auth::Account) -> crate::activity::Who {
        crate::activity::Who { id: Some(a.id.clone()), username: Some(a.username.clone()), ip: Some(self.ip.clone()) }
    }
    /// The site's own address for links (PUBLIC_URL, else the request's host).
    pub fn base_url(&self, public_url: &str) -> String {
        if public_url.is_empty() { format!("{}://{}", if self.https { "https" } else { "http" }, self.host) } else { public_url.to_owned() }
    }
}

fn first_header<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name).and_then(|v| v.to_str().ok())
}

/// The client's address: the peer, or (from a trusted proxy) the first untrusted hop of X-Forwarded-For,
/// read right to left, as proxy-addr does.
fn client_ip(state: &AppState, peer: IpAddr, headers: &HeaderMap) -> (IpAddr, bool) {
    let trust = &state.cfg.trust_proxy;
    if !trust.trusts(peer) {
        return (peer, false);
    }
    let mut addr = peer;
    if let Some(xff) = first_header(headers, "x-forwarded-for") {
        for hop in xff.split(',').rev() {
            let Ok(ip) = hop.trim().parse::<IpAddr>() else { break };
            addr = ip;
            if !trust.trusts(ip) {
                break;
            }
        }
    }
    (addr, true)
}

fn show_ip(ip: IpAddr) -> String {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or_else(|| v6.to_string(), |v4| format!("::ffff:{v4}")),
        IpAddr::V4(v4) => v4.to_string(),
    }
}

/// The sign-in token of an API request: "Authorization: Bearer <token>" or `?token=` (media URLs).
fn read_token(headers: &HeaderMap, query: Option<&str>) -> (Option<String>, bool) {
    if let Some(t) = first_header(headers, "authorization").and_then(|h| h.strip_prefix("Bearer ")) {
        return (Some(t.to_owned()), true);
    }
    let from_query = query.and_then(|q| url::form_urlencoded::parse(q.as_bytes()).find(|(k, _)| k == "token").map(|(_, v)| v.into_owned()));
    (from_query, false)
}

/// The first layer every request meets.
pub async fn context(State(state): State<AppState>, mut req: Request, next: Next) -> Response {
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map_or(IpAddr::from([127, 0, 0, 1]), |c| c.0.ip());
    let headers = req.headers();
    let (ip, trusted) = client_ip(&state, peer, headers);
    let https = trusted
        && first_header(headers, "x-forwarded-proto")
            .and_then(|p| p.split(',').next())
            .is_some_and(|p| p.trim().eq_ignore_ascii_case("https"));
    let host = (if trusted { first_header(headers, "x-forwarded-host") } else { None })
        .or_else(|| first_header(headers, "host"))
        .unwrap_or("localhost")
        .to_owned();
    let (token, in_header) = read_token(headers, req.uri().query());
    let ctx = Ctx { ip: show_ip(ip), https, host, token: token.clone() };

    // the account behind the token, once per request; the routes' extractors read it from here
    let mut refresh = None;
    let mut device = None;
    let token_auth = match token {
        None => TokenAuth::None,
        // a native app's device token (account/devices.rs): same account checks, no sliding JWT
        Some(t) if t.starts_with(crate::account::devices::ACCESS_PREFIX) => {
            let st = state.clone();
            let ip = ctx.ip.clone();
            match state.db.call(move |c| Ok(crate::account::devices::verify(c, &st.devices, &t, &ip)?)).await {
                Ok(Some((user, id))) => {
                    device = Some(crate::account::devices::DeviceId(id));
                    TokenAuth::Ok(user)
                }
                _ => TokenAuth::Refused,
            }
        }
        Some(t) => {
            let secret = state.cfg.jwt_secret.clone();
            let res = state.db.call(move |c| Ok(auth::authenticate(c, &secret, &t))).await;
            match res {
                Ok(Ok((claims, user))) => {
                    if in_header && crate::util::now_secs() - claims.iat > auth::REFRESH_AFTER_SECS {
                        refresh = Some(state.sign(&user));
                    }
                    TokenAuth::Ok(user)
                }
                _ => TokenAuth::Refused,
            }
        }
    };
    let is_shared = req.uri().path().starts_with("/shared/");
    req.extensions_mut().insert(ctx.clone());
    req.extensions_mut().insert(token_auth);
    if let Some(d) = device {
        req.extensions_mut().insert(d);
    }

    let busy = state.idle.busy();
    let mut res = next.run(req).await;
    drop(busy);

    let h = res.headers_mut();
    // sliding sessions: API calls with a day-old token (not media URLs) get a fresh one
    if let Some(v) = refresh.and_then(|t| HeaderValue::from_str(&t).ok()) {
        h.insert("x-refresh-token", v);
    }
    security_headers(h, is_shared, https);
    res
}

/// Baseline security headers for every response.
fn security_headers(h: &mut HeaderMap, is_shared: bool, https: bool) {
    // never send ?token= URLs to other sites in the Referer header
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("same-origin"));
    h.entry(header::X_CONTENT_TYPE_OPTIONS).or_insert(HeaderValue::from_static("nosniff"));
    if !is_shared {
        h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
        // a page opened from here (a shared link, a file) can't reach back into the signed-in window
        h.insert(HeaderName::from_static("cross-origin-opener-policy"), HeaderValue::from_static("same-origin"));
    }
    let is_html = h.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| t.starts_with("text/html"));
    if is_html && !h.contains_key(header::CONTENT_SECURITY_POLICY) {
        h.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'self'"),
        );
    }
    if https && !h.contains_key(header::STRICT_TRANSPORT_SECURITY) {
        h.insert(header::STRICT_TRANSPORT_SECURITY, HeaderValue::from_static("max-age=31536000"));
    }
    h.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=(), usb=()"),
    );
}

/// Gzip JSON answers over 4 KB when the browser takes it: a library of thousands of videos shrinks 5–10×.
pub async fn gzip_json(req: Request, next: Next) -> Response {
    let accepts = req
        .headers()
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|p| p.trim().starts_with("gzip")));
    let res = next.run(req).await;
    if !accepts || res.headers().contains_key(header::CONTENT_ENCODING) {
        return res;
    }
    let is_json = res.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| t.contains("json"));
    if !is_json {
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, 256 * 1024 * 1024).await else {
        return (StatusCode::INTERNAL_SERVER_ERROR, "").into_response();
    };
    if bytes.len() < 4096 {
        return Response::from_parts(parts, Body::from(bytes));
    }
    let packed = tokio::task::spawn_blocking(move || gzip(&bytes, 5)).await.unwrap_or_default();
    let vary = parts.headers.get(header::VARY).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let vary = vary.map_or_else(|| "Accept-Encoding".to_owned(), |v| format!("{v}, Accept-Encoding"));
    if let Ok(v) = HeaderValue::from_str(&vary) {
        parts.headers.insert(header::VARY, v);
    }
    parts.headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(packed))
}

pub fn gzip(data: &[u8], level: u32) -> Vec<u8> {
    use std::io::Write;
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::new(level));
    let _ = enc.write_all(data);
    enc.finish().unwrap_or_default()
}

pub fn gunzip(data: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut out = Vec::new();
    let _ = flate2::read::GzDecoder::new(data).read_to_end(&mut out);
    out
}

/// A request body as JSON: `application/json`, or a plain form post (zip and backup downloads are real
/// navigations, so the browser streams them to disk), read into an object of strings. An empty body is
/// `{}`, like `request.body || {}`. Bodies over LIMIT bytes answer 413.
pub struct JsonBody<const LIMIT: usize = 1_048_576>(pub Value);

impl<const LIMIT: usize> JsonBody<LIMIT> {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }
    pub fn str(&self, key: &str) -> String {
        crate::util::str_of(self.0.get(key))
    }
    pub fn obj(&self) -> &Map<String, Value> {
        static EMPTY: std::sync::LazyLock<Map<String, Value>> = std::sync::LazyLock::new(Map::new);
        self.0.as_object().unwrap_or(&EMPTY)
    }
}

impl<S: Send + Sync, const LIMIT: usize> FromRequest<S> for JsonBody<LIMIT> {
    type Rejection = AppError;
    async fn from_request(req: Request, _: &S) -> Result<Self, Self::Rejection> {
        let ctype = req.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
        let bytes = axum::body::to_bytes(req.into_body(), LIMIT).await.map_err(|_| AppError::too_large("That request is too large."))?;
        Ok(JsonBody(parse_body(&ctype, &bytes)?))
    }
}

pub fn parse_body(ctype: &str, bytes: &Bytes) -> Result<Value, AppError> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Object(Map::new()));
    }
    if ctype.starts_with("application/x-www-form-urlencoded") {
        let map: Map<String, Value> =
            url::form_urlencoded::parse(bytes).map(|(k, v)| (k.into_owned(), Value::String(v.into_owned()))).collect();
        return Ok(Value::Object(map));
    }
    serde_json::from_slice(bytes).map_err(|e| AppError::bad(format!("Body is not valid JSON: {e}")))
}

/// The query string as a map (`request.query`).
pub struct Query(pub std::collections::HashMap<String, String>);

impl Query {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.0.get(k).map(String::as_str).filter(|s| !s.is_empty())
    }
}

impl<S: Send + Sync> FromRequestParts<S> for Query {
    type Rejection = AppError;
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let q = parts.uri.query().unwrap_or("");
        Ok(Query(url::form_urlencoded::parse(q.as_bytes()).into_owned().collect()))
    }
}

/// A 302 to `to` (what the pages always answered for a sign-in, not axum's 303).
pub fn found(to: &str) -> Response {
    let mut res = StatusCode::FOUND.into_response();
    if let Ok(v) = HeaderValue::from_str(to) {
        res.headers_mut().insert(header::LOCATION, v);
    }
    res
}

/// JSON with a status.
pub fn json_status(status: StatusCode, v: Value) -> Response {
    (status, axum::Json(v)).into_response()
}

/// Add a Set-Cookie header without dropping others.
pub fn add_cookie(res: &mut Response, cookie: &str) {
    if let Ok(v) = HeaderValue::from_str(cookie) {
        res.headers_mut().append(header::SET_COOKIE, v);
    }
}

/// JSON answer with Set-Cookie headers.
pub fn json_with_cookies(v: Value, cookies: impl IntoIterator<Item = String>) -> Response {
    let mut res = axum::Json(v).into_response();
    for c in cookies {
        add_cookie(&mut res, &c);
    }
    res
}

/// Unknown /api routes answer in JSON; any other page goes to the 404 page.
pub async fn not_found(State(state): State<AppState>, method: Method, uri: axum::http::Uri) -> Response {
    if !uri.path().starts_with("/api/")
        && (method == Method::GET || method == Method::HEAD)
        && let Ok(html) = tokio::fs::read(state.cfg.web("hub/404.html")).await
    {
        return (StatusCode::NOT_FOUND, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response();
    }
    json_status(StatusCode::NOT_FOUND, serde_json::json!({ "error": "Not found" }))
}

/// A blocking writer whose bytes become a streamed response body: for zips and backups, written on a
/// blocking thread while the response goes out.
#[derive(Clone)]
pub struct BodyWriter(tokio::sync::mpsc::Sender<std::io::Result<Bytes>>);

impl BodyWriter {
    pub fn channel() -> (Self, axum::body::Body) {
        let (tx, mut rx) = tokio::sync::mpsc::channel::<std::io::Result<Bytes>>(8);
        let stream = futures_util::stream::poll_fn(move |cx| rx.poll_recv(cx));
        (Self(tx), axum::body::Body::from_stream(stream))
    }

    /// Break the download off, so the browser reports a failed one instead of keeping a cut file as whole.
    pub fn fail(&self, why: &str) {
        let _ = self.0.blocking_send(Err(std::io::Error::other(why.to_owned())));
    }
}

impl std::io::Write for BodyWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .blocking_send(Ok(Bytes::copy_from_slice(buf)))
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::BrokenPipe, "download stopped"))?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
