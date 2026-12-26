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
    let mut zip = ZipWriter::new_stream(out.clone());
    let done = add_files(cfg, entries, &mut zip);
    if let Err(e) = &done {
        // before `zip` is dropped: it closes the archive then, and a cut one would look whole
        out.fail(&e.to_string());
        return done;
    }
    zip.finish()?;
    Ok(())
}

/// The options for an entry: compressed files are stored (a level is refused for those), others deflated fast.
fn options(name: &str, size: i64) -> SimpleFileOptions {
    let o = SimpleFileOptions::default().large_file(size > 0xF000_0000);
    if STORED.is_match(name) {
        o.compression_method(CompressionMethod::Stored)
    } else {
        o.compression_method(CompressionMethod::Deflated).compression_level(Some(1))
    }
}

fn add_files<W: Write + std::io::Seek>(
    cfg: &Config,
    entries: Vec<(FileRow, String)>,
    zip: &mut ZipWriter<W>,
) -> zip::result::ZipResult<()> {
    let names = unique_names(&entries.iter().map(|e| e.1.clone()).collect::<Vec<_>>());
    let key = cfg.key();
    let mut buf = vec![0u8; 256 * 1024];
    let mut missing = Vec::new();
    for ((f, _), name) in entries.into_iter().zip(names) {
        let Ok(mut src) = std::fs::File::open(disk_path_of(cfg, &f)) else {
            missing.push(name);
            continue;
        };
        zip.start_file(&*name, options(&name, f.size_bytes))?;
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
    if !missing.is_empty() {
        // said in the zip itself: nothing else reaches the person once the download has begun
        tracing::warn!("zip download: {} files have no data on the disk", missing.len());
        zip.start_file("_missing files.txt", options("txt", 0))?;
        writeln!(zip, "The data of these files is missing on the server:\n\n{}", missing.join("\n"))?;
    }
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
    use std::io::{Cursor, Read, Write};

    use super::{options, unique_names};

    #[test]
    fn names_are_made_unique_and_safe() {
        let n = |v: &[&str]| unique_names(&v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
        assert_eq!(n(&["a.jpg", "A.jpg", "a.jpg"]), ["a.jpg", "A (2).jpg", "a (3).jpg"]);
        assert_eq!(n(&["../x", "d/notes", "d/notes"]), ["_/x", "d/notes", "d/notes (2)"]);
        assert_eq!(n(&["..\\..\\x", "/etc/passwd", "a//b", ""]), ["_/_/x", "etc/passwd", "a/b", "untitled"]);
    }

    #[test]
    fn stored_and_compressed_entries_can_both_be_written() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["clip.mp4", "song.m4a", "note.txt"] {
            zip.start_file(name, options(name, 5)).unwrap();
            zip.write_all(b"hello").unwrap();
        }
        let mut read = zip::ZipArchive::new(zip.finish().unwrap()).unwrap();
        assert_eq!(read.len(), 3);
        for i in 0..3 {
            let mut text = String::new();
            read.by_index(i).unwrap().read_to_string(&mut text).unwrap();
            assert_eq!(text, "hello");
        }
    }
}
