//! The .akbx format and what goes into a backup.
//!
//!   "AKBX" 0x01 | u32 header length | header JSON (salt, iv, scrypt cost, check)
//!   AES-256-CTR( entries… ) | HMAC-SHA256(header + ciphertext)
//!
//! Keys: scrypt(passphrase, salt) → 32 bytes for AES + 32 bytes for the HMAC. `check` lets a wrong
//! passphrase fail at once instead of after the whole file.
//!
//! Each entry: u8 type (1 = entry, 0 = end) | u16 name length | name | u8 gzip | u64 stored length |
//! stored bytes. The manifest and the databases are gzipped at level 9. Stored files are already
//! encrypted (random-looking), so they are kept as they are.
//!
//! The export carries the MASTER_KEY inside the encrypted body, so it restores on a server with a
//! different key: .enc files are re-keyed on the way in.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use hmac::{Hmac, Mac};
use regex::Regex;
use rusqlite::Connection;
use sha2::Sha256;
use unicode_normalization::UnicodeNormalization;

use crate::apps::{RETIRED_APP_IDS, app_ids};
use crate::config::Config;

pub const MAGIC: &[u8] = b"AKBX\x01";
pub const ENTRY: u8 = 1;
pub const END: u8 = 0;

/// scrypt cost: N = 2^15, r = 8, p = 1.
#[derive(Clone, Copy)]
pub struct Cost {
    pub n: u64,
    pub r: u32,
    pub p: u32,
}

pub const SCRYPT: Cost = Cost { n: 1 << 15, r: 8, p: 1 };
/// The most memory scrypt may use for a backup's key.
const SCRYPT_MAX_MEMORY: u64 = 256 * 1024 * 1024;

pub struct Keys {
    pub enc: [u8; 32],
    pub mac: [u8; 32],
}

pub fn derive_keys(passphrase: &str, salt: &[u8], cost: Cost) -> anyhow::Result<Keys> {
    if !cost.n.is_power_of_two() || cost.n < 2 || cost.n > 1 << 20 || cost.r == 0 || cost.r > 32 || cost.p == 0 || cost.p > 16 {
        anyhow::bail!("That backup file is damaged.");
    }
    // the cost is read from the backup before the passphrase is checked: scrypt needs 128·N·r bytes,
    // so a crafted file could ask for gigabytes. Backups use 32 MB; allow 8 times that.
    if 128 * cost.n * u64::from(cost.r) > SCRYPT_MAX_MEMORY {
        anyhow::bail!("That backup file is damaged.");
    }
    let log_n = u8::try_from(cost.n.trailing_zeros())?;
    let params = scrypt::Params::new(log_n, cost.r, cost.p, 64).map_err(|_| anyhow::anyhow!("That backup file is damaged."))?;
    let pass: String = passphrase.nfc().collect();
    let mut out = [0u8; 64];
    scrypt::scrypt(pass.as_bytes(), salt, &params, &mut out).map_err(|_| anyhow::anyhow!("That backup file is damaged."))?;
    let mut keys = Keys { enc: [0; 32], mac: [0; 32] };
    keys.enc.copy_from_slice(&out[..32]);
    keys.mac.copy_from_slice(&out[32..]);
    Ok(keys)
}

pub fn mac(key: &[u8; 32]) -> Hmac<Sha256> {
    <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC takes any key length")
}

/// The value that tells a right passphrase from a wrong one before the body is read.
pub fn check_value(mac_key: &[u8; 32]) -> String {
    let mut m = mac(mac_key);
    m.update(b"akulavbox-backup");
    hex::encode(m.finalize().into_bytes())[..32].to_owned()
}

pub fn entry_header(name: &str, gzip: bool, length: u64) -> Vec<u8> {
    let n = name.as_bytes();
    let mut b = Vec::with_capacity(12 + n.len());
    b.push(ENTRY);
    b.extend_from_slice(&u16::try_from(n.len()).unwrap_or(u16::MAX).to_be_bytes());
    b.extend_from_slice(n);
    b.push(u8::from(gzip));
    b.extend_from_slice(&length.to_be_bytes());
    b
}

/// A consistent copy of a live database (works while the server writes).
pub fn snapshot(c: &Connection, dest: &Path) -> rusqlite::Result<()> {
    let _ = std::fs::remove_file(dest);
    c.execute_batch(&format!("VACUUM INTO {}", crate::db::quote_path(dest)))
}

pub struct DataFile {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
}

static STORED_FILE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.(enc|plain)$").expect("valid regex"));
static SAFE_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.-]+$").expect("valid regex"));
/// Leftovers of interrupted uploads and imports, and SQLite's side files, stay out.
static SKIP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|/)(tmp|import-[^/]*)(/|$)|\.(db|sqlite)-(wal|shm|journal)$|\.part$").expect("valid regex"));
static IS_DB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\.(db|sqlite)$").expect("valid regex"));

/// `apps/<app>/<path>` for an app this server has.
pub static APP_ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    let ids: Vec<&str> = app_ids().collect();
    Regex::new(&format!(r"^apps/({})/((?:[A-Za-z0-9_.-]+/)*[A-Za-z0-9_.-]+)$", ids.join("|"))).expect("valid regex")
});
/// A removed app: older backups still have its files, which a restore reads past.
pub static RETIRED_ENTRY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^apps/({})/", RETIRED_APP_IDS.join("|"))).expect("valid regex"));
/// AkulavBox's own entries.
pub static CORE_ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(manifest\.json|akulavbox\.db|users/[A-Za-z0-9_-]+/[A-Za-z0-9_-]+\.(enc|plain)|private/cookies/[A-Za-z0-9_-]+\.enc)$")
        .expect("valid regex")
});

fn size_of(p: &Path) -> Option<u64> {
    std::fs::metadata(p).ok().filter(std::fs::Metadata::is_file).map(|m| m.len())
}

/// Every stored file of an existing account, plus saved cookies, plus the apps' files.
pub fn list_data(cfg: &Config, c: &Connection) -> rusqlite::Result<Vec<DataFile>> {
    let users: Vec<String> = {
        let mut st = c.prepare("SELECT id FROM users")?;
        st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
    };
    let mut out = Vec::new();
    for u in &users {
        let dir = cfg.users_dir.join(u);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut names: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        for n in names.into_iter().filter(|n| STORED_FILE.is_match(n)) {
            let path = dir.join(&n);
            if let Some(size) = size_of(&path) {
                out.push(DataFile { name: format!("users/{u}/{n}"), path, size });
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(cfg.private_dir.join("cookies")) {
        for e in entries.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if let Some(user) = n.strip_suffix(".enc")
                && users.iter().any(|u| u == user)
                && let Some(size) = size_of(&e.path())
            {
                out.push(DataFile { name: format!("private/cookies/{n}"), path: e.path(), size });
            }
        }
    }
    out.extend(list_apps(cfg).0);
    Ok(out)
}

/// The apps' folders: (plain files, databases). Everything in DATA_DIR/<app>/ goes in as
/// apps/<app>/<path>; databases are snapshotted and gzipped.
pub fn list_apps(cfg: &Config) -> (Vec<DataFile>, Vec<DataFile>) {
    fn walk(dir: &Path, rel: &str, id: &str, files: &mut Vec<DataFile>, dbs: &mut Vec<DataFile>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for e in entries {
            let name = e.file_name().to_string_lossy().into_owned();
            let r = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            if SKIP.is_match(&r) || !SAFE_NAME.is_match(&name) {
                continue;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                walk(&e.path(), &r, id, files, dbs);
            } else if t.is_file() {
                let f = DataFile { name: format!("apps/{id}/{r}"), path: e.path(), size: size_of(&e.path()).unwrap_or(0) };
                if IS_DB.is_match(&name) { dbs.push(f) } else { files.push(f) }
            }
        }
    }
    let (mut files, mut dbs) = (Vec::new(), Vec::new());
    for id in app_ids() {
        walk(&cfg.app_data_dir(id), "", id, &mut files, &mut dbs);
    }
    (files, dbs)
}

/// The rough size of an export, for the Admin page.
pub fn estimate(cfg: &Config, c: &Connection) -> rusqlite::Result<serde_json::Value> {
    let files = list_data(cfg, c)?;
    let mut db_bytes: u64 = [&cfg.db_path, &cfg.trove_db_path].iter().filter_map(|p| size_of(p)).sum();
    db_bytes += list_apps(cfg).1.iter().map(|d| d.size).sum::<u64>();
    let bytes: u64 = files.iter().map(|f| f.size).sum::<u64>() + (db_bytes as f64 / 3.0).round() as u64;
    Ok(serde_json::json!({ "files": files.len(), "bytes": bytes }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crafted_scrypt_cost_is_refused() {
        // 128 · 2^20 · 32 = 4 GB: refused before scrypt runs
        assert!(derive_keys("x", b"salt", Cost { n: 1 << 20, r: 32, p: 1 }).is_err());
        assert!(derive_keys("x", b"salt", Cost { n: 1 << 21, r: 8, p: 1 }).is_err());
        // what backups use passes
        assert!(derive_keys("x", b"salt", Cost { n: 1 << 10, r: 8, p: 1 }).is_ok());
    }

    #[test]
    fn check_value_and_entry_header() {
        let k = [7u8; 32];
        assert_eq!(check_value(&k).len(), 32);
        let h = entry_header("akulavbox.db", true, 258);
        assert_eq!(h, [&[1u8, 0, 12][..], b"akulavbox.db", &[1], &258u64.to_be_bytes()].concat());
    }

    #[test]
    fn entry_names() {
        assert!(CORE_ENTRY.is_match("users/u-1/f-2.enc"));
        assert!(!CORE_ENTRY.is_match("users/../x.enc"));
        assert!(APP_ENTRY.is_match("apps/tasks/tasks.db"));
        assert!(!APP_ENTRY.is_match("apps/budget/budget.db"));
        assert!(RETIRED_ENTRY.is_match("apps/budget/budget.db"));
        assert!(RETIRED_ENTRY.is_match("apps/documents/x/y.pdf"));
    }
}
