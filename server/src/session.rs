//! One sign-in for every app. AkulavBox's own API reads the JWT in the Authorization header (stored by
//! the page). The apps (Tick) are page navigations, so the same JWT also travels in the HttpOnly
//! cookie `akb_session`. It is checked exactly like the header (signature, account still exists,
//! token_version), so "sign out everywhere", a password change or deleting the account ends it in
//! every app at once.
//!
//! The AkulavBox API never reads this cookie: the browser sends a cookie on its own, and the API has no
//! CSRF tokens. The apps that read it have their own CSRF defence (a custom header), and SameSite=Lax
//! keeps it off cross-site POSTs.

use axum::http::HeaderMap;
use axum::http::header::{COOKIE, HOST, ORIGIN, REFERER};

use crate::auth::{self, Account};
use crate::http::Ctx;
use crate::state::AppState;

pub const COOKIE_NAME: &str = "akb_session";

pub fn parse_cookies(header: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for part in header.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        let k = k.trim();
        if k.is_empty() || out.iter().any(|(n, _)| n == k) {
            continue;
        }
        if let Ok(v) = percent_encoding::percent_decode_str(v.trim()).decode_utf8() {
            out.push((k.to_owned(), v.into_owned()));
        }
    }
    out
}

/// The session token in the request's cookies.
pub fn read(headers: &HeaderMap) -> Option<String> {
    headers.get_all(COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(parse_cookies).find(|(k, _)| k == COOKIE_NAME).map(|(_, v)| v)
}

/// Set-Cookie value for a token; it lives exactly as long as the token.
pub fn cookie_for(ctx: &Ctx, secret: &str, token: &str) -> String {
    let max_age = auth::decode(secret, token).map_or(7 * 86400, |c| (c.exp - crate::util::now_secs()).max(0));
    format!("{COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}", if ctx.https { "; Secure" } else { "" })
}

pub fn clear_cookie(ctx: &Ctx) -> String {
    format!("{COOKIE_NAME}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0{}", if ctx.https { "; Secure" } else { "" })
}

/// The signed-in account from the cookie, with the token, and a Set-Cookie to send when the token was
/// refused (clear it) or is older than a day (a fresh one: sliding sessions).
pub struct CookieSession {
    pub user: Option<(Account, String)>,
    pub set_cookie: Option<String>,
}

pub async fn user_of(state: &AppState, ctx: &Ctx, headers: &HeaderMap) -> CookieSession {
    let Some(token) = read(headers) else { return CookieSession { user: None, set_cookie: None } };
    let secret = state.cfg.jwt_secret.clone();
    let t = token.clone();
    let res = state.db.call(move |c| Ok(auth::authenticate(c, &secret, &t))).await;
    match res {
        Ok(Ok((claims, user))) => {
            let set_cookie = (crate::util::now_secs() - claims.iat > auth::REFRESH_AFTER_SECS)
                .then(|| cookie_for(ctx, &state.cfg.jwt_secret, &state.sign(&user)));
            CookieSession { user: Some((user, token)), set_cookie }
        }
        _ => CookieSession { user: None, set_cookie: Some(clear_cookie(ctx)) },
    }
}

/// Same-origin check for state-changing requests: Origin (or Referer) must name this host.
pub fn same_origin(headers: &HeaderMap) -> bool {
    let from = headers.get(ORIGIN).or_else(|| headers.get(REFERER)).and_then(|v| v.to_str().ok());
    let Some(from) = from else { return true }; // not a browser: no cookie theft either way
    let host = headers.get(HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    url::Url::parse(from).is_ok_and(|u| {
        let h = u.host_str().unwrap_or("");
        let with_port = u.port().map_or_else(|| h.to_owned(), |p| format!("{h}:{p}"));
        with_port == host
    })
}

/// A path on this server to go back to after signing in, never another site.
pub fn safe_next(n: Option<&str>) -> String {
    match n {
        Some(s) if s.len() < 2000 && s.starts_with('/') && !s[1..].starts_with(['/', '\\']) && !s.chars().any(char::is_whitespace) => {
            s.to_owned()
        }
        _ => "/".to_owned(),
    }
}

pub fn login_url(next: Option<&str>) -> String {
    let to = safe_next(next);
    if to == "/" {
        "/login".into()
    } else {
        format!("/login?next={}", percent_encoding::utf8_percent_encode(&to, crate::http::URI_COMPONENT))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_stays_on_this_site() {
        assert_eq!(safe_next(Some("/tasks/today")), "/tasks/today");
        assert_eq!(safe_next(Some("//evil.example")), "/");
        assert_eq!(safe_next(Some("/\\evil")), "/");
        assert_eq!(safe_next(Some("https://evil.example")), "/");
        assert_eq!(login_url(Some("/tasks/")), "/login?next=%2Ftasks%2F");
    }

    #[test]
    fn cookies_parse_first_wins() {
        let c = parse_cookies("a=1; akb_session=x%20y; akb_session=z");
        assert_eq!(c.iter().find(|(k, _)| k == "akb_session").unwrap().1, "x y");
    }
}
