//! Sign-in cookies for link downloads (age-restricted or members-only videos). Each account can save a
//! cookies.txt export from its browser. It is kept encrypted (16-byte IV, then AES-256-CTR with
//! MASTER_KEY) and only written out in plain text into a job's private work folder while yt-dlp runs.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::crypto;
use crate::config::Config;
use crate::error::{AppError, AppResult};

const MAX_BYTES: usize = 1024 * 1024;

fn dir(cfg: &Config) -> PathBuf {
    cfg.private_dir.join("cookies")
}

fn file_of(cfg: &Config, user_id: &str) -> PathBuf {
    let safe: String = user_id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
    dir(cfg).join(format!("{safe}.enc"))
}

/// A Netscape cookies.txt or a JSON export (array of { domain, name, value, … }), as Netscape text.
pub fn normalize(raw: &str) -> AppResult<String> {
    let text = raw.trim_start_matches('\u{feff}').trim();
    if text.is_empty() {
        return Err(AppError::bad("Paste the contents of a cookies.txt file."));
    }
    if text.len() > MAX_BYTES {
        return Err(AppError::bad("That cookie file is larger than 1 MB."));
    }
    if text.starts_with('[') || text.starts_with('{') {
        let parsed: Value = serde_json::from_str(text).map_err(|_| AppError::bad("That JSON couldn’t be read."))?;
        let list = match parsed {
            Value::Array(a) => a,
            Value::Object(mut o) => o.remove("cookies").and_then(|v| v.as_array().cloned()).unwrap_or_default(),
            _ => Vec::new(),
        };
        let lines: Vec<String> = list
            .iter()
            .filter(|c| crate::js::truthy(c.get("name")) && crate::js::truthy(c.get("domain")))
            .map(|c| {
                let domain = crate::js::string(c.get("domain"));
                let exp_v = c.get("expirationDate").filter(|v| crate::js::truthy(Some(v))).or_else(|| c.get("expires"));
                let exp = crate::js::num(exp_v).floor();
                let exp = if exp.is_finite() { exp as i64 } else { 0 };
                let path =
                    c.get("path").filter(|v| crate::js::truthy(Some(v))).map_or_else(|| "/".to_owned(), |p| crate::js::string(Some(p)));
                [
                    domain.clone(),
                    if domain.starts_with('.') { "TRUE" } else { "FALSE" }.into(),
                    path,
                    if crate::js::truthy(c.get("secure")) { "TRUE" } else { "FALSE" }.into(),
                    exp.to_string(),
                    crate::js::string(c.get("name")),
                    crate::js::string(c.get("value")),
                ]
                .join("\t")
            })
            .collect();
        if lines.is_empty() {
            return Err(AppError::bad("No cookies found in that JSON."));
        }
        return Ok(format!("# Netscape HTTP Cookie File\n{}\n", lines.join("\n")));
    }
    let rows: Vec<&str> = text.lines().filter(|l| !l.is_empty() && (!l.starts_with('#') || l.starts_with("#HttpOnly_"))).collect();
    if rows.is_empty() || !rows.iter().all(|l| l.split('\t').count() >= 7) {
        return Err(AppError::bad(
            "That isn’t a cookies.txt file. Export one with a browser extension (Netscape format), then paste or upload it.",
        ));
    }
    Ok(format!("# Netscape HTTP Cookie File\n{}\n", rows.join("\n")))
}

fn domains_of(text: &str) -> Vec<String> {
    text.split('\n')
        .filter(|l| !l.is_empty() && !l.starts_with("# "))
        .map(|l| {
            let d = l.split('\t').next().unwrap_or("");
            let d = d.strip_prefix("#HttpOnly_").unwrap_or(d);
            let d = d.strip_prefix('.').unwrap_or(d);
            d.strip_prefix("www.").unwrap_or(d).to_owned()
        })
        .filter(|d| !d.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub fn save(cfg: &Config, user_id: &str, raw: &str) -> AppResult<Value> {
    let text = normalize(raw)?;
    std::fs::create_dir_all(dir(cfg))?;
    let dest = file_of(cfg, user_id);
    let tmp = dest.with_extension("enc.tmp");
    std::fs::write(&tmp, crypto::seal_with_iv(&cfg.key(), text.as_bytes()))?;
    std::fs::rename(&tmp, &dest)?;
    Ok(info(cfg, user_id))
}

pub fn read(cfg: &Config, user_id: &str) -> Option<String> {
    let buf = std::fs::read(file_of(cfg, user_id)).ok()?;
    if buf.len() < 17 {
        return None;
    }
    String::from_utf8(crypto::open_with_iv(&cfg.key(), &buf)?).ok()
}

pub fn info(cfg: &Config, user_id: &str) -> Value {
    let Some(text) = read(cfg, user_id) else { return json!({ "saved": false, "sites": [] }) };
    let updated = std::fs::metadata(file_of(cfg, user_id))
        .and_then(|m| m.modified())
        .ok()
        .map(|t| chrono::DateTime::<chrono::Utc>::from(t).format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string());
    let mut sites = domains_of(&text);
    sites.truncate(40);
    json!({ "saved": true, "sites": sites, "updated_at": updated })
}

pub fn remove(cfg: &Config, user_id: &str) -> bool {
    std::fs::remove_file(file_of(cfg, user_id)).is_ok()
}

/// Write the account's cookies into a job's work folder for yt-dlp; the path, or None.
pub fn write_for(cfg: &Config, user_id: &str, work_dir: &Path) -> Option<PathBuf> {
    let text = read(cfg, user_id)?;
    let p = work_dir.join("cookies.txt");
    std::fs::write(&p, text).ok()?;
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_export_becomes_netscape() {
        let t = normalize(r#"[{"domain":".youtube.com","name":"a","value":"b","secure":true,"expirationDate":1700000000.5}]"#).unwrap();
        assert_eq!(t, "# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t1700000000\ta\tb\n");
        assert_eq!(domains_of(&t), vec!["youtube.com"]);
        assert!(normalize("hello").is_err());
    }
}
