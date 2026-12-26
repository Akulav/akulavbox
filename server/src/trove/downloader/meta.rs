//! Details of a download from yt-dlp's JSON: title, creator, date, tags.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

const TAGS_MAX: usize = 60;

static UNSAFE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[\\/:*?"<>|\x00-\x1f]+"#).expect("valid regex"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid regex"));
static HASHTAG: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^\p{L}\p{N}_&#/])#([\p{L}\p{N}_][\p{L}\p{N}_-]{0,79})").expect("valid regex"));

fn s(v: Option<&Value>) -> String {
    crate::js::string(v.filter(|v| crate::js::truthy(Some(v))))
}

/// A file name from a title: no characters that file systems refuse, at most 180 characters.
pub fn clean_title(t: &str) -> String {
    let t = UNSAFE.replace_all(t, " ");
    let t = SPACES.replace_all(&t, " ");
    let t = crate::util::take_chars(t.trim(), 180);
    if t.is_empty() { "Download".into() } else { t }
}

/// "20240131" → "2024-01-31".
pub fn iso_date(d: Option<&Value>) -> Option<String> {
    let d = s(d);
    (d.len() == 8 && d.chars().all(|c| c.is_ascii_digit())).then(|| format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]))
}

fn list(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a.iter().map(|x| crate::js::string(Some(x))).collect(),
        Some(Value::String(s)) => s.split(',').map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

/// Tags for a download. yt-dlp's `tags` is only part of it: YouTube shows the description's #hashtags
/// above the title, and many sites only fill `categories`. Up to 60 unique tags, the site's own first.
pub fn tags_of(info: &Value) -> Vec<String> {
    let text = format!("{}\n{}", s(info.get("title")), s(info.get("description")));
    let hashtags: Vec<String> =
        HASHTAG.captures_iter(&text).map(|m| m[1].to_owned()).filter(|t| !t.chars().all(|c| c.is_ascii_digit())).collect();
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let all = list(info.get("tags")).into_iter().chain(hashtags).chain(list(info.get("categories"))).chain(list(info.get("genres")));
    for raw in all {
        let t = SPACES.replace_all(raw.trim_start_matches('#'), " ");
        let t = crate::util::take_chars(t.trim(), 80);
        let k = t.to_lowercase();
        if t.is_empty() || !seen.insert(k) {
            continue;
        }
        out.push(t);
        if out.len() >= TAGS_MAX {
            break;
        }
    }
    out
}

pub fn creator_of(info: &Value, audio: bool) -> String {
    let order: &[&str] = if audio { &["artist", "creator", "uploader", "channel"] } else { &["channel", "uploader", "creator", "artist"] };
    let c = order.iter().map(|k| s(info.get(*k))).find(|v| !v.is_empty()).unwrap_or_else(|| "Unknown".into());
    let first = crate::util::take_chars(c.split(',').next().unwrap_or("").trim(), 120);
    if first.is_empty() { "Unknown".into() } else { first }
}

/// The creator's own page on the site a download came from. Most sites report its address; for some
/// yt-dlp only has the creator's id, and the page follows from it.
pub fn creator_page(info: &Value) -> Option<String> {
    let web = |u: String| super::links::check_url(&u).is_none().then_some(u);
    if let Some(u) = ["uploader_url", "channel_url"].iter().find_map(|k| web(s(info.get(*k)))) {
        return Some(u);
    }
    let video = url::Url::parse(&s(info.get("webpage_url"))).ok()?;
    let host = video.host_str()?;
    let site = host.rsplit('.').nth(1)?;
    let (id, channel, uploader) = (s(info.get("uploader_id")), s(info.get("channel")), s(info.get("uploader")));
    let (before, name) = match site {
        // "name" is a model; the others come with their path ("/channels/name", "/users/name")
        "pornhub" | "pornhubpremium" => (if id.starts_with('/') { "" } else { "/model/" }, id),
        "spankbang" => ("/profile/", id),
        "instagram" => ("/", channel),
        "reddit" => ("/user/", uploader),
        _ => return None,
    };
    if name.trim_matches('/').is_empty() {
        return None;
    }
    let page = video.join(&format!("{before}{name}")).ok()?;
    // an id is only ever a path on the same site
    if page.host_str() != Some(host) { None } else { web(page.into()) }
}

/// "1.2 GB", "340.0 MB", "12 KB".
pub fn fmt_bytes(n: u64) -> String {
    let n = n as f64;
    if n >= 1024f64.powi(3) {
        format!("{:.1} GB", n / 1024f64.powi(3))
    } else if n >= 1024f64.powi(2) {
        format!("{:.1} MB", n / 1024f64.powi(2))
    } else {
        format!("{} KB", ((n / 1024.0).round() as u64).max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn titles_tags_dates() {
        assert_eq!(clean_title("a/b:  c?"), "a b c");
        assert_eq!(clean_title("  "), "Download");
        assert_eq!(iso_date(Some(&json!("20240131"))).as_deref(), Some("2024-01-31"));
        let info = json!({ "title": "Hi #Rust", "description": "x #123 #rust #Cats", "tags": ["Music"], "categories": "Music, Pets" });
        assert_eq!(tags_of(&info), vec!["Music", "Rust", "Cats", "Pets"]);
        assert_eq!(creator_of(&json!({ "uploader": "A, B" }), false), "A");
        assert_eq!(fmt_bytes(2_500_000), "2.4 MB");
    }

    #[test]
    fn creator_pages() {
        let page = |v: Value| creator_page(&v);
        let yt = json!({ "uploader_url": "https://www.youtube.com/@a", "channel_url": "https://www.youtube.com/channel/UC1" });
        assert_eq!(page(yt).as_deref(), Some("https://www.youtube.com/@a"));
        assert_eq!(page(json!({ "channel_url": "https://x.com/a" })).as_deref(), Some("https://x.com/a"));
        let ph = |id: &str| page(json!({ "webpage_url": "https://www.pornhub.com/view_video.php?viewkey=1", "uploader_id": id }));
        assert_eq!(ph("some-one").as_deref(), Some("https://www.pornhub.com/model/some-one"));
        assert_eq!(ph("/channels/povd").as_deref(), Some("https://www.pornhub.com/channels/povd"));
        assert_eq!(ph("//evil.example/x"), None);
        assert_eq!(ph(""), None);
        assert_eq!(page(json!({ "uploader_url": "javascript:alert(1)", "webpage_url": "https://example.com/v" })), None);
    }
}
