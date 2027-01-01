//! More qualities for sites yt-dlp has no extractor for. It then takes the address in the page's
//! `<video>` tag, often a middling default, and can't tell its resolution, while the page's quality
//! buttons link the same video under names that differ only there (`clip_720p.mp4`, `clip_1080p.mp4`).
//! This finds those in the page and adds them to yt-dlp's details, so the usual format choice sees them.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use base64::Engine;
use regex::Regex;
use serde_json::{Value, json};

static HEIGHT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:^|[^0-9a-z])(\d{3,4})p(?:[^0-9a-z]|$)").expect("valid regex"));
static FILE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\.(mp4|m4v|webm|mov|mkv)$").expect("valid regex"));
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s"'<>\\`]+"#).expect("valid regex"));

/// A video file's height, going by its name, and what its address has in common with its other
/// qualities: the host and the path without the height.
fn named(raw: &str) -> Option<(i64, String)> {
    let u = url::Url::parse(raw).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let path = u.path();
    if !FILE.is_match(path) {
        return None;
    }
    let digits = HEIGHT.captures(path.rsplit('/').next()?)?.get(1)?.as_str().to_owned();
    let height = digits.parse().ok().filter(|h| (100..=4320).contains(h))?;
    let rest = path.to_ascii_lowercase().replace(&format!("{digits}p"), "*");
    Some((height, format!("{}:{:?}{rest}", u.host_str()?, u.port_or_known_default())))
}

/// Whether the page is worth a look: yt-dlp knows no format's height, but a file name tells one.
pub fn unlabelled(info: &Value) -> bool {
    info["formats"].as_array().is_some_and(|all| {
        all.iter().all(|f| f["height"].as_i64().is_none()) && all.iter().any(|f| f["url"].as_str().and_then(named).is_some())
    })
}

/// The pages in what `yt-dlp --dump-pages` printed: each is a line of base64 after its announcement.
pub fn pages(out: &str) -> String {
    let (mut text, mut next) = (String::new(), false);
    for line in out.lines() {
        if next && let Ok(b) = base64::engine::general_purpose::STANDARD.decode(line.trim()) {
            text.push_str(&String::from_utf8_lossy(&b));
            text.push('\n');
        }
        next = line.contains("Dumping request to ");
    }
    text
}

/// Names the heights of the formats yt-dlp found and adds the same video's other qualities from the
/// page. Only addresses on the same host that differ in nothing but the height count, so a related
/// video is never taken for this one.
pub fn add_from_page(info: &mut Value, page: &str) {
    let Some(formats) = info["formats"].as_array_mut() else { return };
    let mut found: BTreeMap<i64, Value> = BTreeMap::new();
    let mut same = Vec::new();
    for f in formats.iter_mut() {
        let Some((height, video)) = f["url"].as_str().and_then(named) else { continue };
        f["height"] = json!(height);
        same.push((video, f.clone()));
        found.insert(height, Value::Null);
    }
    // addresses inside scripts and attributes are escaped
    let page = page.replace("\\/", "/").replace("\\u0026", "&").replace("&amp;", "&");
    for link in LINK.find_iter(&page) {
        let Some((height, video)) = named(link.as_str()) else { continue };
        if found.contains_key(&height) {
            continue;
        }
        let Some((_, like)) = same.iter().find(|(v, _)| *v == video) else { continue };
        // the format it resembles brings the headers the site expects
        let mut f = like.clone();
        f["url"] = json!(link.as_str());
        f["height"] = json!(height);
        f["format_id"] = json!(format!("page-{height}p"));
        if let Some(o) = f.as_object_mut() {
            for k in ["format", "resolution", "width", "filesize", "filesize_approx", "tbr", "vbr", "aspect_ratio"] {
                o.remove(k);
            }
        }
        found.insert(height, f);
    }
    formats.extend(found.into_values().filter(|f| !f.is_null()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(urls: &[&str]) -> Value {
        json!({ "formats": urls.iter().map(|u| json!({ "format_id": "0", "url": u, "height": null, "http_headers": { "Referer": "r" } })).collect::<Vec<_>>() })
    }
    fn heights(v: &Value) -> Vec<i64> {
        v["formats"].as_array().unwrap().iter().filter_map(|f| f["height"].as_i64()).collect()
    }

    #[test]
    fn finds_the_other_qualities() {
        let mut v = info(&["https://cdn.example.com/a/45_720p.mp4?k=1"]);
        assert!(unlabelled(&v));
        add_from_page(
            &mut v,
            r#"<a href="https://cdn.example.com/a/45_240p.mp4?k=2&amp;t=3">240</a> {file:"https:\/\/cdn.example.com\/a\/45_1080p.mp4?k=4"}
               <a href="https://cdn.example.com/a/45_1080p.mp4?k=5">again</a>
               <a href="https://cdn.example.com/b/46_480p.mp4">another video</a> <a href="https://other.example.com/a/45_360p.mp4">another host</a>"#,
        );
        assert_eq!(heights(&v), [720, 240, 1080]);
        assert_eq!(v["formats"][1]["url"], "https://cdn.example.com/a/45_240p.mp4?k=2&t=3");
        assert_eq!(v["formats"][2]["url"], "https://cdn.example.com/a/45_1080p.mp4?k=4");
        assert_eq!(v["formats"][2]["http_headers"]["Referer"], "r");
    }

    #[test]
    fn leaves_other_videos_alone() {
        assert!(!unlabelled(&json!({ "formats": [{ "url": "https://x.example/a_720p.mp4", "height": 720 }] })));
        assert!(!unlabelled(&info(&["https://x.example/a.mp4"])));
        assert!(!unlabelled(&info(&["https://x.example/a_720p.m3u8"])));
        assert!(!unlabelled(&json!({ "title": "no formats" })));
    }

    #[test]
    fn reads_dumped_pages() {
        let b64 = base64::engine::general_purpose::STANDARD.encode("<p>hi</p>");
        assert_eq!(
            pages(&format!("[generic] x: Downloading\n[generic] Dumping request to https://x/\n{b64}\n[info] done\n")),
            "<p>hi</p>\n"
        );
        assert_eq!(pages("nothing here"), "");
    }
}
