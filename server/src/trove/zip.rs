//! Zip downloads, streamed while they are written: files are decrypted one at a time on a blocking
//! thread and sent as they are compressed, so a big folder never sits in memory or on disk.

use std::collections::HashSet;
use std::io::{Read, Write};
use std::sync::LazyLock;

use axum::http::header;
use axum::response::{IntoResponse, Response};
use ctr::cipher::StreamCipher;
use regex::Regex;
use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use super::crypto;
use super::storage::{FileRow, disk_path_of};
use crate::config::Config;
use crate::http::BodyWriter;

/// Already-compressed formats are stored as they are: the same size, far less CPU.
static STORED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\.(jpe?g|png|gif|webp|avif|heic|heif|mp4|m4v|mov|webm|mkv|avi|mp3|m4a|aac|ogg|opus|flac|zip|7z|rar|gz|xz|bz2|epub|docx|xlsx|pptx|pdf)$")
        .expect("valid regex")
});

/// De-duplicated names ("a.jpg", "a (2).jpg"); a folder called ".." can't climb out of wherever the
/// zip is unpacked. Backslashes count as separators (Windows tools read them so), and empty parts
/// (a leading "/") are dropped, so no name is absolute.
pub fn unique_names(names: &[String]) -> Vec<String> {
    let mut used = HashSet::new();
    names
        .iter()
        .map(|name| {
            let name = name
                .split(['/', '\\'])
                .filter(|s| !s.is_empty())
                .map(|s| if s == "." || s == ".." { "_" } else { s })
                .collect::<Vec<_>>()
                .join("/");
            let name = if name.is_empty() { "untitled".to_owned() } else { name };
            let mut n = name.clone();
            let mut i = 2;
            while used.contains(&n.to_lowercase()) {
                let slash = name.rfind('/').map_or(0, |s| s + 1);
                n = match name.rfind('.') {
                    Some(dot) if dot > slash => format!("{} ({i}){}", &name[..dot], &name[dot..]),
                    _ => format!("{name} ({i})"),
                };
                i += 1;
            }
            used.insert(n.to_lowercase());
            n
        })
        .collect()
}

fn write_all(cfg: &Config, entries: Vec<(FileRow, String)>, out: BodyWriter) -> zip::result::ZipResult<()> {
    let names = unique_names(&entries.iter().map(|e| e.1.clone()).collect::<Vec<_>>());
    let mut zip = ZipWriter::new_stream(out);
    let key = cfg.key();
    let mut buf = vec![0u8; 256 * 1024];
    for ((f, _), name) in entries.into_iter().zip(names) {
        let path = disk_path_of(cfg, &f);
        let Ok(mut src) = std::fs::File::open(&path) else { continue };
        let method = if STORED.is_match(&name) { CompressionMethod::Stored } else { CompressionMethod::Deflated };
        let opts =
            SimpleFileOptions::default().compression_method(method).compression_level(Some(1)).large_file(f.size_bytes > 0xFFFF_FFFF);
        zip.start_file(name, opts)?;
        let mut cipher = f.is_encrypted.then(|| crypto::ctr_at(&key, &f.iv(), 0));
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if let Some(c) = cipher.as_mut() {
                c.apply_keystream(&mut buf[..n]);
            }
            zip.write_all(&buf[..n])?;
        }
    }
    zip.finish()?;
    Ok(())
}

/// Answer with `<name>.zip` holding `entries` (a file and its path inside the zip).
pub fn send(cfg: &Config, name: &str, entries: Vec<(FileRow, String)>) -> Response {
    let (out, body) = BodyWriter::channel();
    let cfg = cfg.clone();
    tokio::task::spawn_blocking(move || {
        if let Err(e) = write_all(&cfg, entries, out) {
            tracing::warn!("zip download stopped: {e}");
        }
    });
    (
        [
            (header::CONTENT_TYPE, "application/zip".to_owned()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{}.zip", crate::http::encode_component(name))),
        ],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::unique_names;

    #[test]
    fn names_are_made_unique_and_safe() {
        let n = |v: &[&str]| unique_names(&v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(n(&["a.jpg", "A.jpg", "a.jpg"]), ["a.jpg", "A (2).jpg", "a (3).jpg"]);
        assert_eq!(n(&["../x", "d/notes", "d/notes"]), ["_/x", "d/notes", "d/notes (2)"]);
        assert_eq!(n(&["..\\..\\x", "/etc/passwd", "a//b", ""]), ["_/_/x", "etc/passwd", "a/b", "untitled"]);
    }
}
