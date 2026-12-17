//! Streaming a stored file to the browser: decrypted on the fly, with Range requests (video seeking),
//! an ETag, and a sandbox CSP so an uploaded file can never run script on this origin.

use std::time::UNIX_EPOCH;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};

use super::storage::{FileRow, disk_path_of, read_range};
use crate::config::Config;
use crate::error::{AppError, AppResult};

fn set(res: &mut Response, name: header::HeaderName, value: &str) {
    if let Ok(v) = HeaderValue::from_str(value) {
        res.headers_mut().insert(name, v);
    }
}

/// Send `f`; `download` makes it an attachment.
pub async fn serve_file(cfg: &Config, headers: &HeaderMap, f: &FileRow, download: bool) -> AppResult<Response> {
    let path = disk_path_of(cfg, f);
    let meta = tokio::fs::metadata(&path).await.map_err(|_| AppError::not_found("File data missing on the server"))?;
    let total = meta.len();
    let mime = f.mime();
    let mut start = 0u64;
    let mut end = total.saturating_sub(1);
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::trim);
    let mut partial = false;

    if let (Some(r), true) = (range, total > 0) {
        let unsatisfiable = || {
            let mut res = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
            set(&mut res, header::CONTENT_RANGE, &format!("bytes */{total}"));
            res
        };
        let Some((a, b)) = r.strip_prefix("bytes=").and_then(|s| s.split_once('-')) else { return Ok(unsatisfiable()) };
        let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
        if !digits(a) || !digits(b) || (a.is_empty() && b.is_empty()) {
            return Ok(unsatisfiable());
        }
        if a.is_empty() {
            // suffix range: the last N bytes
            start = total.saturating_sub(b.parse::<u64>().unwrap_or(u64::MAX));
        } else {
            start = a.parse().unwrap_or(u64::MAX);
            end = if b.is_empty() { total - 1 } else { b.parse::<u64>().unwrap_or(u64::MAX).min(total - 1) };
        }
        if start >= total || start > end {
            return Ok(unsatisfiable());
        }
        partial = true;
    }

    let mtime = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    let etag = format!("\"{total:x}-{mtime:x}\"");
    let not_modified = range.is_none() && headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) == Some(etag.as_str());
    let mut res = if not_modified {
        StatusCode::NOT_MODIFIED.into_response()
    } else if total == 0 {
        Response::new(Body::empty())
    } else {
        let mut r = Response::new(read_range(cfg, f, start, end).await?);
        if partial {
            *r.status_mut() = StatusCode::PARTIAL_CONTENT;
            set(&mut r, header::CONTENT_RANGE, &format!("bytes {start}-{end}/{total}"));
        }
        set(&mut r, header::CONTENT_LENGTH, &(end - start + 1).to_string());
        r
    };
    if total == 0 && !not_modified {
        set(&mut res, header::CONTENT_LENGTH, "0");
    }
    set(&mut res, header::ACCEPT_RANGES, "bytes");
    set(&mut res, header::CONTENT_TYPE, &mime);
    set(&mut res, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    // revalidate every time: files can be edited in place
    set(&mut res, header::ETAG, &etag);
    set(&mut res, header::CACHE_CONTROL, "private, no-cache");
    // uploaded files must never run scripts on our origin (that would expose the sign-in token)
    if let Some(csp) = super::mime::file_csp(&mime) {
        set(&mut res, header::CONTENT_SECURITY_POLICY, csp);
    }
    let disposition =
        format!("{}; filename*=UTF-8''{}", if download { "attachment" } else { "inline" }, crate::http::encode_component(&f.filename));
    set(&mut res, header::CONTENT_DISPOSITION, &disposition);
    Ok(res)
}
