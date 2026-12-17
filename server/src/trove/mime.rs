//! Extension → MIME type, used when the browser didn't send a useful type on upload, and when serving
//! files so previews (PDF, audio, text…) work inline. Also the sandbox CSP for user files.

use std::sync::LazyLock;

use regex::Regex;

const MAP: &[(&str, &str)] = &[
    // images
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("bmp", "image/bmp"),
    ("ico", "image/x-icon"),
    ("svg", "image/svg+xml"),
    ("heic", "image/heic"),
    // video
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("mov", "video/mp4"),
    ("webm", "video/webm"),
    ("mkv", "video/x-matroska"),
    ("ogv", "video/ogg"),
    ("avi", "video/x-msvideo"),
    // audio
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("flac", "audio/flac"),
    ("ogg", "audio/ogg"),
    ("oga", "audio/ogg"),
    ("opus", "audio/ogg"),
    ("m4a", "audio/mp4"),
    ("aac", "audio/aac"),
    ("weba", "audio/webm"),
    // documents
    ("pdf", "application/pdf"),
    ("docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
    ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"),
    ("xls", "application/vnd.ms-excel"),
    ("pptx", "application/vnd.openxmlformats-officedocument.presentationml.presentation"),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("ods", "application/vnd.oasis.opendocument.spreadsheet"),
    ("zip", "application/zip"),
    ("7z", "application/x-7z-compressed"),
    ("rar", "application/vnd.rar"),
    ("gz", "application/gzip"),
    ("tar", "application/x-tar"),
    // text
    ("txt", "text/plain"),
    ("log", "text/plain"),
    ("md", "text/markdown"),
    ("markdown", "text/markdown"),
    ("csv", "text/csv"),
    ("tsv", "text/tab-separated-values"),
    ("json", "application/json"),
    ("xml", "application/xml"),
    ("html", "text/html"),
    ("htm", "text/html"),
    ("css", "text/css"),
    ("js", "text/javascript"),
    ("mjs", "text/javascript"),
    ("ts", "text/plain"),
    ("yml", "text/yaml"),
    ("yaml", "text/yaml"),
];

/// A plain "type/subtype" (the browser's upload type is client input; anything odd is ignored).
static MIME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9!#$&^_.+-]{0,63}/[a-z0-9][a-z0-9!#$&^_.+-]{0,126}$").expect("valid regex"));

pub fn ext_of(filename: &str) -> String {
    filename.rfind('.').map_or_else(String::new, |i| filename[i + 1..].to_lowercase())
}

pub fn by_ext(ext: &str) -> Option<&'static str> {
    MAP.iter().find(|(e, _)| *e == ext).map(|(_, m)| *m)
}

pub fn guess(filename: &str, provided: Option<&str>) -> String {
    let p = provided.unwrap_or("").split(';').next().unwrap_or("").trim().to_lowercase();
    if !p.is_empty() && p != "application/octet-stream" && MIME_RE.is_match(&p) {
        return p;
    }
    by_ext(&ext_of(filename)).unwrap_or("application/octet-stream").to_owned()
}

/// CSP for a user file opened directly on our origin. Everything is sandboxed (no scripts, no
/// same-origin access to the sign-in token): a stored type is whatever the uploader's browser claimed.
/// PDFs are the exception, since browsers refuse to show a PDF in a sandboxed document.
pub fn file_csp(mime: &str) -> Option<&'static str> {
    let m = mime.split(';').next().unwrap_or("").trim().to_lowercase();
    (m != "application/pdf")
        .then_some("sandbox; default-src 'none'; img-src 'self' data: blob:; media-src 'self' data: blob:; style-src 'unsafe-inline'")
}

/// A file or folder name: no path separators or control characters, at most 255 characters.
pub fn clean_name(s: &str) -> String {
    let cleaned: String = s.trim().chars().map(|c| if c == '/' || c == '\\' { '_' } else { c }).filter(|c| u32::from(*c) > 0x1f).collect();
    crate::util::take_chars(&cleaned, 255)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses() {
        assert_eq!(guess("a.JPG", None), "image/jpeg");
        assert_eq!(guess("a.bin", Some("application/octet-stream")), "application/octet-stream");
        assert_eq!(guess("a.txt", Some("text/plain; charset=utf-8")), "text/plain");
        assert_eq!(guess("a.txt", Some("bad type!")), "text/plain");
        assert_eq!(clean_name(" a/b\\c\u{1} "), "a_b_c");
    }
}
