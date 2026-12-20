//! Versioned page assets for every app: the scripts and styles of a page are served at
//! `<prefix>~<revision>/<path>`, cached for a year, gzipped once in memory. A cached asset is answered
//! from memory on the async worker; only reading or re-checking the files goes to the blocking pool.
//!
//! One revision for the whole server: a hash of every asset file's path, size and date (the hub,
//! Trove, Tick, Vue and the viewer libraries). Pages are sent with their asset URLs rewritten to it
//! (attributes, the import map), and so are the absolute imports inside the scripts; relative imports
//! stay under the same revision on their own. So a reload costs no request for an unchanged file, and
//! a browser can never mix an old cached module with a new page.
//!
//! A URL with another revision (a page cached from before an update) still gets the current file, with
//! no-cache. The files are re-checked (sizes and dates) at most every 2 seconds when a page is sent, so
//! an edit or an update shows without a restart.
//!
//! Tailwind: a page's `<style type="text/tailwindcss">` (its theme) is replaced by a link to
//! `<its root>tailwind.css`, which `build-css` compiled from that theme and the app's sources.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use regex::Regex;
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::state::AppState;

static ASSET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.(?:js|mjs|css)$").expect("valid regex"));
static TW_STYLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)<style type="text/tailwindcss">(.*?)</style>"#).expect("valid regex"));
static TW_SCRIPT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"[ \t]*<script src="/hub/vendor/tailwind\.js"></script>\r?\n?"#).expect("valid regex"));
static INLINE_SCRIPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<script(\s[^>]*)?>(.*?)</script>").expect("valid regex"));
/// A quoted absolute path to a script or style, one pattern per quote (no backreferences in `regex`).
static QUOTED: LazyLock<[Regex; 3]> =
    LazyLock::new(|| ['"', '\'', '`'].map(|q| Regex::new(&format!(r"{q}(/[\w./-]+\.(?:js|mjs|css)){q}")).expect("valid regex")));
static VERSIONED_URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(/(?:.*/)?)~([^/]+)/(.+)$").expect("valid regex"));
static REL_OK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\w./-]+$").expect("valid regex"));

const RECHECK: Duration = Duration::from_secs(2);

pub struct Root {
    /// The URL the page uses today ('/tasks/'); Trove's files are at the site's root ('/').
    pub prefix: &'static str,
    pub dir: PathBuf,
    /// Where they are versioned ('/box/' for Trove).
    pub versioned: &'static str,
    pub skip: Option<Regex>,
}

pub struct Page {
    pub html: String,
    pub csp: String,
    pub etag: String,
}

struct Asset {
    /// Only the gzipped copy is kept of what compresses; the rare client without gzip gets it unpacked.
    gz: Option<Bytes>,
    body: Option<Bytes>,
    ctype: &'static str,
}

#[derive(Default)]
struct Inner {
    rev: String,
    /// Shared, not cloned per request: it holds every asset path.
    index: Arc<HashSet<PathBuf>>,
    checked: Option<Instant>,
    cache: HashMap<PathBuf, Arc<Asset>>,
    pages: HashMap<PathBuf, Arc<Page>>,
}

pub struct Assets {
    roots: Vec<Root>,
    /// Files served as they are, at fixed URLs: '/hub/vendor/vue.js', '/hub/lib/pdf.min.js'.
    vendor: HashMap<String, PathBuf>,
    inner: Mutex<Inner>,
}

impl Assets {
    pub fn new(cfg: &crate::config::Config) -> Self {
        let mut roots = vec![
            Root {
                prefix: "/hub/",
                dir: cfg.web("hub"),
                versioned: "/hub/",
                skip: Some(Regex::new(r"[\\/]hub[\\/](brand|vendor|lib)([\\/]|$)").expect("valid regex")),
            },
            Root { prefix: "/tasks/", dir: cfg.web("apps/tasks/public"), versioned: "/tasks/", skip: None },
            Root { prefix: "/", dir: cfg.web("apps/trove/public"), versioned: "/box/", skip: None },
        ];
        roots.sort_by_key(|r| std::cmp::Reverse(r.prefix.len()));
        let mut vendor = HashMap::new();
        vendor.insert("/hub/vendor/vue.js".to_owned(), cfg.web("hub/vendor/vue.js"));
        if let Ok(entries) = std::fs::read_dir(cfg.web("hub/lib")) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.ends_with(".js") || name.ends_with(".css") {
                    vendor.insert(format!("/hub/lib/{name}"), e.path());
                }
            }
        }
        Self { roots, vendor, inner: Mutex::new(Inner::default()) }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn walk(dir: &Path, skip: Option<&Regex>, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for e in entries {
            let p = e.path();
            if skip.is_some_and(|s| s.is_match(&p.to_string_lossy())) {
                continue;
            }
            if p.is_dir() {
                Self::walk(&p, skip, out);
            } else {
                let name = e.file_name().to_string_lossy().into_owned();
                if ASSET.is_match(&name) || name.ends_with(".html") {
                    out.push(p);
                }
            }
        }
    }

    /// Every asset file, and a hash of their paths, sizes and dates: changes when any file does.
    fn scan(&self) -> (HashSet<PathBuf>, String) {
        let mut files = Vec::new();
        for r in &self.roots {
            Self::walk(&r.dir, r.skip.as_ref(), &mut files);
        }
        files.extend(self.vendor.values().cloned());
        let mut h = Sha1::new();
        let mut index = HashSet::new();
        for f in files {
            if let Ok(m) = std::fs::metadata(&f) {
                let mtime = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
                h.update(format!("{}:{}:{mtime};", f.to_string_lossy(), m.len()).as_bytes());
                index.insert(f);
            }
        }
        (index, crate::util::b64url(&h.finalize())[..10].to_owned())
    }

    /// The current revision, re-checked at most every 2 seconds.
    pub fn revision(&self) -> String {
        {
            let g = self.lock();
            if g.checked.is_some_and(|t| t.elapsed() < RECHECK) {
                return g.rev.clone();
            }
        }
        let (index, rev) = self.scan();
        let mut g = self.lock();
        g.checked = Some(Instant::now());
        g.index = Arc::new(index);
        if g.rev != rev {
            g.rev = rev;
            g.cache.clear();
            g.pages.clear();
        }
        g.rev.clone()
    }

    /// The file behind a page URL ('/tasks/js/ui.js') and its versioned URL.
    fn resolve(&self, url: &str, rev: &str, index: &HashSet<PathBuf>) -> Option<(PathBuf, String)> {
        if let Some(file) = self.vendor.get(url) {
            let (dir, name) = url.rsplit_once('/')?;
            return Some((file.clone(), format!("{dir}/~{rev}/{name}")));
        }
        for r in &self.roots {
            let Some(rel) = url.strip_prefix(r.prefix) else { continue };
            if rel.is_empty() || rel.contains("..") || rel.starts_with('~') {
                return None;
            }
            let file = r.dir.join(rel);
            if r.skip.as_ref().is_some_and(|s| s.is_match(&file.to_string_lossy())) || !index.contains(&file) {
                return None;
            }
            return Some((file, format!("{}~{rev}/{rel}", r.versioned)));
        }
        None
    }

    /// Every quoted asset path that is one of ours, replaced by its versioned URL.
    fn rewrite(&self, text: &str, rev: &str, index: &HashSet<PathBuf>) -> String {
        let mut out = text.to_owned();
        for (re, q) in QUOTED.iter().zip(['"', '\'', '`']) {
            out = re
                .replace_all(&out, |c: &regex::Captures<'_>| match self.resolve(&c[1], rev, index) {
                    Some((_, v)) => format!("{q}{v}{q}"),
                    None => c[0].to_owned(),
                })
                .into_owned();
        }
        out
    }

    fn with_compiled_tailwind(&self, file: &Path, html: &str) -> String {
        if !TW_STYLE.is_match(html) {
            return html.to_owned();
        }
        let Some(r) = self.roots.iter().find(|r| file.starts_with(&r.dir)) else { return html.to_owned() };
        let url = format!("{}tailwind.css", r.prefix);
        let html = TW_SCRIPT.replace(html, "");
        TW_STYLE.replace(&html, format!(r#"<link rel="stylesheet" href="{url}">"#).as_str()).into_owned()
    }

    /// A page's HTML with its asset URLs versioned (kept until the revision changes).
    pub fn page(&self, file: &Path) -> std::io::Result<Arc<Page>> {
        let rev = self.revision();
        if let Some(p) = self.lock().pages.get(file) {
            return Ok(Arc::clone(p));
        }
        let raw = std::fs::read_to_string(file)?;
        let index = Arc::clone(&self.lock().index);
        let html = self.rewrite(&self.with_compiled_tailwind(file, &raw), &rev, &index);
        let etag = format!("\"{}\"", &crate::util::b64url(&Sha1::digest(html.as_bytes()))[..16]);
        let p = Arc::new(Page { csp: page_csp(&html), html, etag });
        self.lock().pages.insert(file.to_path_buf(), Arc::clone(&p));
        Ok(p)
    }

    /// A page from memory when the files were checked less than 2 seconds ago and it is built; else built
    /// on the blocking pool (reading files must not hold up an async worker).
    pub async fn page_async(self: &Arc<Self>, file: PathBuf) -> std::io::Result<Arc<Page>> {
        if self.fresh().is_some()
            && let Some(p) = self.lock().pages.get(&file)
        {
            return Ok(Arc::clone(p));
        }
        let me = Arc::clone(self);
        tokio::task::spawn_blocking(move || me.page(&file)).await.map_err(std::io::Error::other)?
    }

    fn load(&self, file: &Path, rev: &str, index: &HashSet<PathBuf>) -> std::io::Result<Asset> {
        let raw = std::fs::read(file)?;
        let is_vendor = self.vendor.values().any(|v| v == file);
        // vendor files are taken as they are; ours get their imports versioned
        let body: Vec<u8> = if is_vendor { raw } else { self.rewrite(&String::from_utf8_lossy(&raw), rev, index).into_bytes() };
        let ctype = if file.extension().is_some_and(|e| e == "css") { "text/css; charset=utf-8" } else { "text/javascript; charset=utf-8" };
        Ok(if body.len() > 1024 {
            Asset { gz: Some(Bytes::from(crate::http::gzip(&body, 9))), body: None, ctype }
        } else {
            Asset { gz: None, body: Some(Bytes::from(body)), ctype }
        })
    }

    /// The revision and file index when they were checked less than 2 seconds ago (no disk needed).
    fn fresh(&self) -> Option<(String, Arc<HashSet<PathBuf>>)> {
        let g = self.lock();
        g.checked.is_some_and(|t| t.elapsed() < RECHECK).then(|| (g.rev.clone(), Arc::clone(&g.index)))
    }

    /// Serve `/…/~<rev>/<rel>` when the URL is a versioned asset. Without `can_block`, only from memory:
    /// `NeedsDisk` when the files must be looked at or read first.
    pub fn serve_versioned(self: &Arc<Self>, path: &str, headers: &HeaderMap, can_block: bool) -> Served {
        match self.versioned(path, headers, can_block) {
            Some(Some(res)) => Served::Done(res),
            Some(None) => Served::NeedsDisk,
            None => Served::NotOurs,
        }
    }

    fn versioned(self: &Arc<Self>, path: &str, headers: &HeaderMap, can_block: bool) -> Option<Option<Response>> {
        let caps = VERSIONED_URL.captures(path)?;
        let (dir, asked, rel) = (caps.get(1)?.as_str(), caps.get(2)?.as_str(), caps.get(3)?.as_str());
        let is_vendor_dir = dir == "/hub/vendor/" || dir == "/hub/lib/";
        let is_root = self.roots.iter().any(|r| r.versioned == dir);
        if !is_vendor_dir && !is_root {
            return None;
        }
        if !REL_OK.is_match(rel) || rel.contains("..") {
            return Some(Some(not_found()));
        }
        let (rev, index) = match self.fresh() {
            Some(f) => f,
            None if !can_block => return Some(None),
            None => {
                let rev = self.revision();
                (rev, Arc::clone(&self.lock().index))
            }
        };
        // the versioned prefix back to the URL the files live at
        let url = if is_vendor_dir {
            format!("{dir}{rel}")
        } else {
            self.roots
                .iter()
                .filter(|r| r.versioned == dir)
                .map(|r| format!("{}{rel}", r.prefix))
                .find(|u| self.resolve(u, &rev, &index).is_some())
                .unwrap_or_else(|| format!("{dir}{rel}"))
        };
        let Some((file, _)) = self.resolve(&url, &rev, &index) else { return Some(Some(not_found())) };
        if !ASSET.is_match(&file.to_string_lossy()) {
            return Some(Some(not_found()));
        }
        let cached = self.lock().cache.get(&file).cloned();
        let asset = match cached {
            Some(a) => a,
            None if !can_block => return Some(None),
            None => match self.load(&file, &rev, &index) {
                Ok(a) => {
                    let a = Arc::new(a);
                    self.lock().cache.insert(file.clone(), Arc::clone(&a));
                    a
                }
                Err(_) => return Some(Some(not_found())),
            },
        };
        let cache = if asked == rev { "public, max-age=31536000, immutable" } else { "no-cache" };
        let mut res = Response::builder()
            .header(header::CACHE_CONTROL, cache)
            .header(header::VARY, "Accept-Encoding")
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CONTENT_TYPE, asset.ctype);
        let body = match (&asset.gz, &asset.body) {
            (Some(gz), _) if accepts_gzip(headers) => {
                res = res.header(header::CONTENT_ENCODING, "gzip");
                Body::from(gz.clone())
            }
            (Some(gz), _) => Body::from(crate::http::gunzip(gz)),
            (None, Some(b)) => Body::from(b.clone()),
            (None, None) => Body::empty(),
        };
        Some(Some(res.body(body).unwrap_or_else(|_| not_found())))
    }

    /// Warn at start about pages whose Tailwind stylesheet hasn't been built.
    pub fn check_tailwind(&self) {
        for r in &self.roots {
            let index = r.dir.join("index.html");
            let uses = std::fs::read_to_string(&index).is_ok_and(|h| TW_STYLE.is_match(&h));
            if uses && !r.dir.join("tailwind.css").exists() {
                tracing::warn!(
                    "{} has no tailwind.css: run `cargo run --release --bin build-css` to build the page's styles.",
                    r.dir.display()
                );
            }
        }
    }
}

/// What `serve_versioned` did with a URL.
pub enum Served {
    Done(Response),
    NotOurs,
    NeedsDisk,
}

pub fn accepts_gzip(h: &HeaderMap) -> bool {
    h.get(header::ACCEPT_ENCODING).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("gzip"))
}

fn not_found() -> Response {
    crate::http::json_status(StatusCode::NOT_FOUND, serde_json::json!({ "error": "Not found" }))
}

/// A page answer: no-cache with its ETag (304 when the browser has it), and its CSP.
pub fn page_response(headers: &HeaderMap, p: &Page, csp: Option<&str>) -> Response {
    let mut res = if headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(p.etag.as_str()) {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], p.html.clone()).into_response()
    };
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    if let Ok(v) = HeaderValue::from_str(&p.etag) {
        h.insert(header::ETAG, v);
    }
    if let Some(v) = csp.and_then(|c| HeaderValue::from_str(c).ok()) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    res
}

/// The SHA-256 of an inline script as CSP writes it; browsers hash with line endings normalised.
pub fn script_hash(body: &str) -> String {
    let normal = body.replace("\r\n", "\n").replace('\r', "\n");
    format!("'sha256-{}'", crate::util::b64(&Sha256::digest(normal.as_bytes())))
}

/// The Content-Security-Policy of a page: scripts only from this server, plus its own inline scripts by
/// hash (the theme bootstrap, the import map). 'unsafe-eval' is for Vue's string-template compiler.
pub fn page_csp(html: &str) -> String {
    let mut script = vec!["script-src 'self' 'unsafe-eval'".to_owned()];
    for c in INLINE_SCRIPT.captures_iter(html) {
        let attrs = c.get(1).map_or("", |m| m.as_str());
        let body = c.get(2).map_or("", |m| m.as_str());
        if attrs.contains(" src=") || body.trim().is_empty() {
            continue;
        }
        script.push(script_hash(body));
    }
    [
        "default-src 'self'".to_owned(),
        script.join(" "),
        "style-src 'self' 'unsafe-inline'".into(),
        "font-src 'self' data:".into(),
        "img-src 'self' data: blob:".into(),
        "media-src 'self' data: blob:".into(),
        "connect-src 'self'".into(),
        "worker-src 'self' blob:".into(),
        "frame-src 'self' blob: data:".into(),
        "manifest-src 'self'".into(),
        "object-src 'none'".into(),
        "base-uri 'self'".into(),
        "form-action 'self'".into(),
        "frame-ancestors 'self'".into(),
    ]
    .join("; ")
}

/// The layer in front of the router: versioned asset URLs are answered here.
pub async fn layer(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if req.uri().path().contains("/~") {
        // a cached asset is answered at once; reading or re-checking the files goes to the blocking pool
        match state.assets.serve_versioned(req.uri().path(), req.headers(), false) {
            Served::Done(res) => return res,
            Served::NotOurs => {}
            Served::NeedsDisk => {
                let assets = Arc::clone(&state.assets);
                let path = req.uri().path().to_owned();
                let headers = req.headers().clone();
                let served = tokio::task::spawn_blocking(move || assets.serve_versioned(&path, &headers, true)).await;
                if let Ok(Served::Done(res)) = served {
                    return res;
                }
            }
        }
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csp_hashes_inline_scripts_only() {
        let html = "<script src=\"/a.js\"></script><script type=\"importmap\">\r\n{}\r\n</script><script></script>";
        let csp = page_csp(html);
        assert!(csp.contains(&script_hash("\n{}\n")));
        assert_eq!(csp.matches("'sha256-").count(), 1);
    }
}
