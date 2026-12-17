//! Plain files of the pages (icons, fonts, manifests, unversioned scripts): served as they are, with an
//! ETag and Last-Modified so a browser revalidates instead of downloading again.

use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};

/// The type a page file is served as.
pub fn content_type(path: &Path) -> &'static str {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "txt" | "md" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        "map" => "application/json",
        _ => crate::trove::mime::by_ext(&ext).unwrap_or("application/octet-stream"),
    }
}

/// `dir` joined with a URL's path below it, refusing anything that climbs out.
pub fn safe_join(dir: &Path, rel: &str) -> Option<PathBuf> {
    let decoded = percent_encoding::percent_decode_str(rel).decode_utf8().ok()?;
    let mut out = dir.to_path_buf();
    for c in Path::new(decoded.as_ref()).components() {
        match c {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

/// Send a file, or None when there is no such file.
pub async fn send(path: &Path, headers: &HeaderMap, cache_control: &str) -> Option<Response> {
    let meta = tokio::fs::metadata(path).await.ok().filter(std::fs::Metadata::is_file)?;
    let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    let etag = format!("W/\"{:x}-{:x}\"", meta.len(), mtime);
    let last_modified = meta.modified().ok().map(httpdate);
    let fresh = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(etag.as_str());
    let mut res = if fresh {
        StatusCode::NOT_MODIFIED.into_response()
    } else {
        let body = tokio::fs::read(path).await.ok()?;
        ([(header::CONTENT_TYPE, content_type(path))], Body::from(body)).into_response()
    };
    let h = res.headers_mut();
    for (k, v) in
        [(header::ETAG, Some(etag)), (header::LAST_MODIFIED, last_modified), (header::CACHE_CONTROL, Some(cache_control.to_owned()))]
    {
        if let Some(v) = v.and_then(|v| v.parse().ok()) {
            h.insert(k, v);
        }
    }
    Some(res)
}

/// An HTTP date (RFC 7231).
pub fn httpdate(t: std::time::SystemTime) -> String {
    let dt: chrono::DateTime<chrono::Utc> = t.into();
    dt.format("%a, %d %b %Y %H:%M:%S GMT").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_climbing_out() {
        let d = Path::new("/srv/hub");
        assert!(safe_join(d, "fonts/a.woff2").is_some());
        assert!(safe_join(d, "../secret").is_none());
        assert!(safe_join(d, "%2e%2e/secret").is_none());
        assert!(safe_join(d, "/etc/passwd").is_none());
    }
}
