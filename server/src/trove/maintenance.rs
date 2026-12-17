//! Storage check: compares box/users/ with the database.
//!  - orphans: files on disk that no row points to (left by crashes, old versions or deleted accounts).
//!    Encrypted ones can't be opened any more (their IV was in the missing row), so they are deleted.
//!    Plain ones (shared files) are readable and are recovered into a "Recovered files" folder when
//!    their owner still exists.
//!  - missing: rows whose data is gone. Removed with `purge_file` so every reference goes too.
//!  - usage: Trove's counter drifting from the real total, fixed in place.
//!
//! Files written in the last hour are left alone: an upload may be finishing.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

use regex::Regex;
use rusqlite::{Connection, params};
use serde_json::{Value, json};

use super::storage::{FileRow, purge_file};
use crate::config::Config;
use crate::db::{all, one, trove::usage};

static NAME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([\w-]{1,64})\.(enc|plain)$").expect("valid regex"));
const FRESH: Duration = Duration::from_secs(3600);

struct Orphan {
    owner: Option<String>,
    username: Option<String>,
    name: String,
    path: PathBuf,
    bytes: u64,
    reason: &'static str,
    dir: bool,
    plain: bool,
}

impl Orphan {
    fn json(&self) -> Value {
        let mut v = json!({ "owner": self.owner, "name": self.name, "bytes": self.bytes, "reason": self.reason });
        let o = v.as_object_mut().expect("an object");
        if self.dir {
            o.insert("dir".into(), json!(true));
        } else if self.owner.is_some() {
            o.insert("username".into(), json!(self.username));
            o.insert("plain".into(), json!(self.plain));
        }
        v
    }
}

struct Missing {
    id: String,
    repairable: bool,
    json: Value,
}

struct Report {
    orphans: Vec<Orphan>,
    missing: Vec<Missing>,
    usage: Vec<(String, i64)>,
    public: Value,
}

struct Row {
    id: String,
    owner: String,
    filename: Value,
    size: i64,
    encrypted: bool,
    has_iv: bool,
    trashed: bool,
}

fn ext(encrypted: bool) -> &'static str {
    if encrypted { "enc" } else { "plain" }
}

fn scan_now(cfg: &Config, c: &Connection) -> rusqlite::Result<Report> {
    let users: HashMap<String, (String, i64)> =
        all(c, "SELECT u.id, u.username, COALESCE(g.bytes, 0) AS used_bytes FROM users u LEFT JOIN trove.usage g ON g.user_id = u.id", [])?
            .into_iter()
            .map(|u| (crate::js::string(u.get("id")), (crate::js::string(u.get("username")), u["used_bytes"].as_i64().unwrap_or(0))))
            .collect();
    let rows: Vec<Row> = all(c, "SELECT id, owner_id, filename, size_bytes, is_encrypted, iv_hex, trashed_at FROM files", [])?
        .into_iter()
        .map(|r| Row {
            id: crate::js::string(r.get("id")),
            owner: crate::js::string(r.get("owner_id")),
            filename: r["filename"].clone(),
            size: r["size_bytes"].as_i64().unwrap_or(0),
            encrypted: crate::js::truthy(r.get("is_encrypted")),
            has_iv: crate::js::truthy(r.get("iv_hex")),
            trashed: crate::js::truthy(r.get("trashed_at")),
        })
        .collect();
    let expected: HashMap<String, &Row> = rows.iter().map(|r| (format!("{}/{}.{}", r.owner, r.id, ext(r.encrypted)), r)).collect();
    let by_id: HashMap<&str, &Row> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let mut orphans = Vec::new();
    let mut seen = HashSet::new();
    let (mut disk_files, mut disk_bytes) = (0u64, 0u64);
    let now = SystemTime::now();

    let mut dirs: Vec<_> = std::fs::read_dir(&cfg.users_dir).map(|d| d.flatten().collect()).unwrap_or_default();
    dirs.sort_by_key(std::fs::DirEntry::file_name);
    for d in dirs {
        let dname = d.file_name().to_string_lossy().into_owned();
        let dir = d.path();
        if !d.file_type().is_ok_and(|t| t.is_dir()) {
            if let Ok(m) = std::fs::metadata(&dir) {
                orphans.push(Orphan {
                    owner: None,
                    username: None,
                    name: dname,
                    path: dir,
                    bytes: m.len(),
                    reason: "stray file",
                    dir: false,
                    plain: false,
                });
            }
            continue;
        }
        let owner = users.get(&dname);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for f in entries.flatten() {
            let fname = f.file_name().to_string_lossy().into_owned();
            let p = f.path();
            let Ok(st) = std::fs::metadata(&p) else { continue };
            if st.is_dir() {
                orphans.push(Orphan {
                    owner: Some(dname.clone()),
                    username: None,
                    name: format!("{fname}/"),
                    path: p,
                    bytes: 0,
                    reason: "unexpected folder",
                    dir: true,
                    plain: false,
                });
                continue;
            }
            disk_files += 1;
            disk_bytes += st.len();
            let key = format!("{dname}/{fname}");
            if expected.contains_key(&key) {
                seen.insert(key);
                continue;
            }
            if st.modified().ok().and_then(|m| now.duration_since(m).ok()).is_some_and(|age| age < FRESH) {
                continue;
            }
            let m = NAME_RE.captures(&fname);
            let row = m.as_ref().and_then(|m| by_id.get(&m[1]).copied());
            // the row's own copy is gone but this one has the data: it's how clean() repairs the row
            if let Some(r) = row {
                if r.owner == dname && !dir.join(format!("{}.{}", r.id, ext(r.encrypted))).exists() {
                    continue;
                }
            }
            let reason = if owner.is_none() {
                "account was deleted"
            } else if fname.ends_with(".swap") {
                "unfinished sharing change"
            } else if m.is_none() {
                "unknown file"
            } else if row.is_some() {
                "stale copy (the file was shared or unshared)"
            } else {
                "not in the database"
            };
            let plain = m.as_ref().is_some_and(|m| &m[2] == "plain") && row.is_none() && owner.is_some();
            orphans.push(Orphan {
                owner: Some(dname.clone()),
                username: owner.map(|o| o.0.clone()),
                name: fname,
                path: p,
                bytes: st.len(),
                reason,
                dir: false,
                plain,
            });
        }
    }

    let mut missing = Vec::new();
    for (key, r) in &expected {
        if seen.contains(key) {
            continue;
        }
        let other = cfg.users_dir.join(&r.owner).join(format!("{}.{}", r.id, ext(!r.encrypted)));
        let repairable = other.exists() && (r.encrypted || r.has_iv);
        missing.push(Missing {
            id: r.id.clone(),
            repairable,
            json: json!({
                "id": r.id, "owner": r.owner, "username": users.get(&r.owner).map(|u| u.0.clone()), "filename": r.filename,
                "bytes": r.size, "trashed": r.trashed, "repairable": repairable,
            }),
        });
    }

    // real usage: every file row (trash included, as quotas count it)
    let mut actual: HashMap<&str, i64> = HashMap::new();
    for r in &rows {
        *actual.entry(r.owner.as_str()).or_default() += r.size;
    }
    let mut usage_rows = Vec::new();
    let mut usage_json = Vec::new();
    for (id, (name, recorded)) in &users {
        let a = actual.get(id.as_str()).copied().unwrap_or(0);
        if *recorded != a {
            usage_rows.push((id.clone(), a));
            usage_json.push(json!({ "id": id, "username": name, "recorded": recorded, "actual": a }));
        }
    }

    let orphan_bytes: u64 = orphans.iter().map(|o| o.bytes).sum();
    let missing_bytes: i64 = missing.iter().map(|m| m.json["bytes"].as_i64().unwrap_or(0)).sum();
    let public = json!({
        "disk_files": disk_files, "disk_bytes": disk_bytes,
        "db_files": rows.len(), "db_bytes": rows.iter().map(|r| r.size).sum::<i64>(),
        "orphans": orphans.iter().map(Orphan::json).collect::<Vec<_>>(), "orphan_bytes": orphan_bytes,
        "recoverable": orphans.iter().filter(|o| o.plain).count(),
        "missing": missing.iter().map(|m| m.json.clone()).collect::<Vec<_>>(), "missing_bytes": missing_bytes,
        "usage": usage_json,
        "checked_at": crate::util::now_iso(),
    });
    Ok(Report { orphans, missing, usage: usage_rows, public })
}

pub fn scan(cfg: &Config, c: &Connection) -> rusqlite::Result<Value> {
    Ok(scan_now(cfg, c)?.public)
}

/// A file type from its first bytes, so recovered files open in the right viewer.
pub fn sniff_ext(p: &std::path::Path) -> &'static str {
    let mut b = [0u8; 16];
    let Ok(mut f) = std::fs::File::open(p) else { return "bin" };
    if f.read(&mut b).is_err() {
        return "bin";
    }
    let has = |at: usize, s: &[u8]| b.get(at..at + s.len()) == Some(s);
    let contains = |s: &[u8]| b.windows(s.len()).any(|w| w == s);
    if b.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpg"
    } else if b.starts_with(&[0x89, 0x50, 0x4e, 0x47]) {
        "png"
    } else if has(0, b"GIF8") {
        "gif"
    } else if has(0, b"RIFF") && has(8, b"WEBP") {
        "webp"
    } else if has(0, b"RIFF") && has(8, b"WAVE") {
        "wav"
    } else if has(4, b"ftyp") {
        if contains(b"M4A") {
            "m4a"
        } else if contains(b"avif") {
            "avif"
        } else if contains(b"heic") || contains(b"mif1") {
            "heic"
        } else {
            "mp4"
        }
    } else if b.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        "mkv"
    } else if has(0, b"%PDF") {
        "pdf"
    } else if has(0, b"PK") {
        "zip"
    } else if has(0, b"ID3") || b.starts_with(&[0xff, 0xfb]) || b.starts_with(&[0xff, 0xf3]) {
        "mp3"
    } else if has(0, b"fLaC") {
        "flac"
    } else if has(0, b"OggS") {
        "ogg"
    } else {
        "bin"
    }
}

/// Fix what the scan found: `(orphans, missing, usage)` pick the parts. Returns counts of what changed.
pub fn clean(cfg: &Config, c: &Connection, orphans: bool, missing: bool, fix_usage: bool) -> rusqlite::Result<Value> {
    let report = scan_now(cfg, c)?;
    let (mut deleted, mut freed, mut recovered, mut repaired, mut removed_rows, mut usage_fixed) = (0, 0u64, 0, 0, 0, 0);

    if orphans {
        let mut recover_into: HashMap<String, String> = HashMap::new();
        for o in &report.orphans {
            if o.plain {
                if let Some(owner) = &o.owner {
                    // a readable shared file that lost its row: give it back to its owner
                    let r: rusqlite::Result<()> = (|| {
                        let folder = match recover_into.get(owner) {
                            Some(f) => f.clone(),
                            None => {
                                let hit: Option<String> = crate::db::scalar(
                                    c,
                                    "SELECT id FROM folders WHERE owner_id = ? AND parent_id IS NULL AND name = 'Recovered files' AND trashed_at IS NULL AND system_key IS NULL",
                                    [owner],
                                )?;
                                let id = hit.unwrap_or_else(|| {
                                    let id = crate::util::uuid();
                                    let _ = c.execute(
                                        "INSERT INTO folders (id, owner_id, parent_id, name) VALUES (?, ?, NULL, 'Recovered files')",
                                        [&id, owner],
                                    );
                                    id
                                });
                                recover_into.insert(owner.clone(), id.clone());
                                id
                            }
                        };
                        let id = o.name.trim_end_matches(".plain");
                        let name = format!("Recovered {}.{}", crate::util::take_chars(id, 8), sniff_ext(&o.path));
                        c.execute(
                            "INSERT INTO files (id, owner_id, folder_id, filename, size_bytes, mime_type, is_encrypted, iv_hex, created_at)
                             VALUES (?, ?, ?, ?, ?, ?, 0, NULL, datetime('now'))",
                            params![id, owner, folder, name, o.bytes as i64, super::mime::guess(&name, None)],
                        )?;
                        Ok(())
                    })();
                    if r.is_ok() {
                        recovered += 1;
                        continue;
                    }
                }
            }
            let gone = if o.dir { std::fs::remove_dir_all(&o.path) } else { std::fs::remove_file(&o.path) };
            if gone.is_ok() {
                deleted += 1;
                freed += o.bytes;
            }
        }
        // folders of deleted accounts that are now empty
        for o in &report.orphans {
            if let Some(owner) = &o.owner {
                if crate::db::scalar::<i64>(c, "SELECT 1 FROM users WHERE id = ?", [owner])?.is_none() {
                    let _ = std::fs::remove_dir(cfg.users_dir.join(owner));
                }
            }
        }
    }

    if missing {
        for m in &report.missing {
            let Some(row) = one(c, "SELECT * FROM files WHERE id = ?", [&m.id])? else { continue };
            let Some(f) = FileRow::from_value(&row) else { continue };
            if m.repairable {
                // the data is there under the other name: point the row at it
                let enc = i64::from(!f.is_encrypted);
                c.execute(
                    "UPDATE files SET is_encrypted = ?1, public_hash = CASE WHEN ?1 = 1 THEN NULL ELSE public_hash END WHERE id = ?2",
                    params![enc, f.id],
                )?;
                repaired += 1;
            } else {
                purge_file(cfg, c, &f)?;
                removed_rows += 1;
            }
        }
    }

    if fix_usage {
        // measured after the steps above, which change the totals
        for (id, actual) in scan_now(cfg, c)?.usage {
            usage::set(c, &id, actual)?;
            usage_fixed += 1;
        }
    }
    Ok(json!({
        "deleted": deleted, "freed_bytes": freed, "recovered": recovered, "repaired": repaired,
        "removed_rows": removed_rows, "usage_fixed": usage_fixed,
    }))
}
