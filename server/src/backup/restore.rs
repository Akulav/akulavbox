//! Restoring a full backup: unpack and verify it into data/import-staging/ (`stage`), then swap it in
//! on the next start, before the database opens (`apply_pending`).
//!
//! The swap is a list of renames recorded in import-staging/swap.json as they happen. A failed rename
//! (Windows: a file held open by antivirus, Explorer or a second server) is retried for a while, then
//! everything already moved is put back and the reason saved in failed.json for the Admin page. A
//! crash in the middle resumes from the journal on the next start. The data a restore replaces goes to
//! data/backups/pre-import-<time>/, so it can be undone by hand.

use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ctr::cipher::StreamCipher;
use flate2::read::GzDecoder;
use hmac::{Hmac, Mac};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use sha2::Sha256;

use super::format::{self, APP_ENTRY, CORE_ENTRY, Cost, END, ENTRY, Keys, RETIRED_ENTRY, SCRYPT};
use crate::apps::app_ids;
use crate::config::Config;
use crate::trove::crypto::{Ctr, ctr_at, iv_from_hex};

/// The import in progress, for the Admin page.
#[derive(Default, Clone)]
pub struct Progress {
    pub running: bool,
    pub step: String,
    pub done: u64,
    pub total: u64,
    pub error: Option<String>,
    pub ready: Option<Value>,
}

pub static STATE: LazyLock<Mutex<Progress>> = LazyLock::new(Mutex::default);
/// What the last start restored, if anything.
pub static RESTORED: OnceLock<Value> = OnceLock::new();

fn progress() -> std::sync::MutexGuard<'static, Progress> {
    STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub fn status_json() -> Value {
    let p = progress().clone();
    json!({ "running": p.running, "step": p.step, "done": p.done, "total": p.total, "error": p.error, "ready": p.ready })
}

pub struct Opened {
    pub header: Value,
    pub keys: Keys,
    pub head: Vec<u8>,
}

/// Read and check the plain header of a backup file; a wrong passphrase fails here.
pub fn open_header(file: &Path, passphrase: &str) -> anyhow::Result<Opened> {
    let mut f = std::fs::File::open(file)?;
    let mut start = [0u8; 9];
    f.read_exact(&mut start).map_err(|_| anyhow::anyhow!("That isn’t an AkulavBox backup (.akbx) file."))?;
    if &start[..5] != format::MAGIC {
        anyhow::bail!("That isn’t an AkulavBox backup (.akbx) file.");
    }
    let len = u32::from_be_bytes([start[5], start[6], start[7], start[8]]) as usize;
    if len > 64 * 1024 {
        anyhow::bail!("That backup file is damaged.");
    }
    let mut hb = vec![0u8; len];
    f.read_exact(&mut hb).map_err(|_| anyhow::anyhow!("That backup file is damaged."))?;
    let header: Value = serde_json::from_slice(&hb).map_err(|_| anyhow::anyhow!("That backup file is damaged."))?;
    let num = |k: &str, d: u64| header["scrypt"][k].as_u64().filter(|n| *n > 0).unwrap_or(d);
    let cost =
        Cost { n: num("N", SCRYPT.n), r: u32::try_from(num("r", u64::from(SCRYPT.r)))?, p: u32::try_from(num("p", u64::from(SCRYPT.p)))? };
    let salt = hex::decode(header["salt"].as_str().unwrap_or("")).map_err(|_| anyhow::anyhow!("That backup file is damaged."))?;
    let keys = format::derive_keys(passphrase, &salt, cost)?;
    if header["check"].as_str() != Some(format::check_value(&keys.mac).as_str()) {
        anyhow::bail!("Wrong passphrase for this backup.");
    }
    let mut head = start.to_vec();
    head.extend_from_slice(&hb);
    Ok(Opened { header, keys, head })
}

fn read_json(dir: &Path, name: &str) -> Option<Value> {
    std::fs::read(dir.join(name)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

/// The process unpacking a backup right now, if it isn't this one.
pub fn staging_by(cfg: &Config) -> Option<u32> {
    let s = read_json(&cfg.import_dir, ".staging")?;
    let pid = u32::try_from(s["pid"].as_u64()?).ok()?;
    (pid != std::process::id() && crate::instance::alive(pid)).then_some(pid)
}

/// The staged restore, with `failed: { error, at }` when the last start couldn't apply it.
pub fn pending(cfg: &Config) -> Option<Value> {
    let mut ready = read_json(&cfg.import_dir, "ready.json")?;
    if let (Some(failed), Some(o)) = (read_json(&cfg.import_dir, "failed.json"), ready.as_object_mut()) {
        o.insert("failed".into(), failed);
    }
    Some(ready)
}

pub fn cancel_pending(cfg: &Config) -> bool {
    if progress().running || staging_by(cfg).is_some() {
        return false;
    }
    let _ = std::fs::remove_dir_all(&cfg.import_dir);
    let mut p = progress();
    p.step.clear();
    p.ready = None;
    p.error = None;
    true
}

/// The decrypted body of a backup, authenticated as it is read.
struct Body<R: Read> {
    src: R,
    left: u64,
    cipher: Ctr,
    mac: Hmac<Sha256>,
}

impl<R: Read> Read for Body<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Ok(0);
        }
        let want = buf.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let n = self.src.read(&mut buf[..want])?;
        if n == 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "The backup file is incomplete."));
        }
        self.mac.update(&buf[..n]);
        self.cipher.apply_keystream(&mut buf[..n]);
        self.left -= n as u64;
        progress().done += n as u64;
        Ok(n)
    }
}

fn read_n(r: &mut impl Read, n: usize) -> anyhow::Result<Vec<u8>> {
    let mut b = vec![0u8; n];
    r.read_exact(&mut b).map_err(|_| anyhow::anyhow!("The backup file is incomplete."))?;
    Ok(b)
}

/// Same bytes, under the current MASTER_KEY instead of the backup's (AES-CTR: same IV, new keystream).
struct Rekey {
    old: Ctr,
    new: Ctr,
}

impl Rekey {
    fn new(old_key: &[u8; 32], new_key: &[u8; 32], iv: &[u8; 16]) -> Self {
        Self { old: ctr_at(old_key, iv, 0), new: ctr_at(new_key, iv, 0) }
    }
    fn apply(&mut self, b: &mut [u8]) {
        self.old.apply_keystream(b);
        self.new.apply_keystream(b);
    }
}

fn key_of(s: &str) -> Option<[u8; 32]> {
    s.as_bytes().try_into().ok()
}

/// Copy exactly `len` bytes of `r` to `out`, transforming them on the way.
fn pipe(r: &mut impl Read, len: u64, out: &mut impl Write, mut f: impl FnMut(&mut [u8])) -> anyhow::Result<()> {
    let mut buf = vec![0u8; 256 * 1024];
    let mut left = len;
    while left > 0 {
        let n = usize::try_from(left.min(buf.len() as u64)).unwrap_or(buf.len());
        r.read_exact(&mut buf[..n]).map_err(|_| anyhow::anyhow!("The backup file is incomplete."))?;
        f(&mut buf[..n]);
        out.write_all(&buf[..n])?;
        left -= n as u64;
    }
    Ok(())
}

/// Unpack and verify a backup into data/import-staging/. The swap happens on the next start.
/// `current_schema` refuses backups from newer versions.
pub fn stage(cfg: &Config, file: &Path, passphrase: &str, current_schema: i64) -> anyhow::Result<Value> {
    {
        let mut p = progress();
        if p.running {
            anyhow::bail!("An import is already running.");
        }
        if let Some(other) = staging_by(cfg) {
            anyhow::bail!("Another import is already running (process {other}). Wait for it to finish or stop it first.");
        }
        *p = Progress { running: true, step: "Checking the passphrase".into(), ..Progress::default() };
    }
    let stage = &cfg.import_dir;
    let mut staged = false;
    let result = (|| -> anyhow::Result<Value> {
        let opened = open_header(file, passphrase)?;
        let size = std::fs::metadata(file)?.len();
        let head_len = opened.head.len() as u64;
        if size < head_len + 32 {
            anyhow::bail!("The backup file is incomplete.");
        }
        if !crate::disk::has_room_for(cfg, size) {
            anyhow::bail!("There isn’t enough free disk space to restore this backup.");
        }
        let _ = std::fs::remove_dir_all(stage);
        std::fs::create_dir_all(stage)?;
        std::fs::write(stage.join(".staging"), json!({ "pid": std::process::id() }).to_string())?;
        staged = true;
        let body_len = size - head_len - 32;
        {
            let mut p = progress();
            p.total = size;
            p.step = "Restoring".into();
        }
        let mut src = std::fs::File::open(file)?;
        std::io::Seek::seek(&mut src, std::io::SeekFrom::Start(head_len))?;
        let mut mac = format::mac(&opened.keys.mac);
        mac.update(&opened.head);
        let iv = iv_from_hex(opened.header["iv"].as_str().unwrap_or(""));
        let mut r = Body { src: BufReader::with_capacity(1024 * 1024, src), left: body_len, cipher: ctr_at(&opened.keys.enc, &iv, 0), mac };
        let local_key = cfg.key();
        let mut manifest: Option<Value> = None;
        let mut ivs: Option<std::collections::HashMap<String, String>> = None;
        let mut old_key: Option<[u8; 32]> = None;

        loop {
            let t = read_n(&mut r, 1)?[0];
            if t == END {
                break;
            }
            if t != ENTRY {
                anyhow::bail!("The backup file is damaged.");
            }
            let nlen = u16::from_be_bytes(read_n(&mut r, 2)?.try_into().map_err(|_| anyhow::anyhow!("The backup file is damaged."))?);
            let name = String::from_utf8(read_n(&mut r, nlen as usize)?).map_err(|_| anyhow::anyhow!("The backup file is damaged."))?;
            let gz = read_n(&mut r, 1)?[0] == 1;
            let len = u64::from_be_bytes(read_n(&mut r, 8)?.try_into().map_err(|_| anyhow::anyhow!("The backup file is damaged."))?);
            // a removed app's files: read past them, so the HMAC still covers the whole file
            if RETIRED_ENTRY.is_match(&name) {
                if len > body_len {
                    anyhow::bail!("The backup file is damaged.");
                }
                pipe(&mut r, len, &mut std::io::sink(), |_| {})?;
                continue;
            }
            let app_entry = APP_ENTRY.captures(&name).map(|c| c[2].to_owned());
            if app_entry.as_ref().is_some_and(|p| p.split('/').any(|s| s == "." || s == ".."))
                || (app_entry.is_none() && !CORE_ENTRY.is_match(&name))
            {
                anyhow::bail!("Unexpected entry in the backup: {name}");
            }
            // entries read whole into memory are small; nothing is bigger than the file
            let cap = if name == "manifest.json" {
                16 * 1024 * 1024
            } else if name.starts_with("private/") {
                1024 * 1024
            } else {
                body_len
            };
            if len > cap {
                anyhow::bail!("The backup file is damaged.");
            }

            if name == "manifest.json" {
                let raw = read_n(&mut r, usize::try_from(len)?)?;
                let m: Value =
                    serde_json::from_slice(&crate::http::gunzip(&raw)).map_err(|_| anyhow::anyhow!("The backup file is damaged."))?;
                if m["schema"].as_i64().unwrap_or(0) > current_schema {
                    anyhow::bail!(
                        "This backup is from a newer AkulavBox ({}). Update this server first.",
                        m["version"].as_str().unwrap_or("?")
                    );
                }
                old_key = m["master_key"].as_str().and_then(key_of).filter(|k| *k != local_key);
                manifest = Some(m);
                continue;
            }
            if manifest.is_none() {
                anyhow::bail!("The backup file is damaged (no manifest).");
            }
            let base = Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            // with a new key, an .enc file the database doesn't list (a leftover) can't be re-keyed and
            // would never open again: leave it out
            if old_key.is_some()
                && name.starts_with("users/")
                && name.ends_with(".enc")
                && !ivs.as_ref().is_some_and(|m| m.contains_key(&base))
            {
                pipe(&mut r, len, &mut std::io::sink(), |_| {})?;
                continue;
            }
            let dest: PathBuf = name.split('/').fold(stage.clone(), |p, s| p.join(s));
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut out = std::io::BufWriter::new(std::fs::File::create(&dest)?);
            if gz && (app_entry.is_some() || name == "akulavbox.db") {
                // a database snapshot
                let mut limited = (&mut r).take(len);
                std::io::copy(&mut GzDecoder::new(&mut limited), &mut out).map_err(|_| anyhow::anyhow!("The backup file is damaged."))?;
                std::io::copy(&mut limited, &mut std::io::sink())?;
                out.flush()?;
                drop(out);
                // files are re-keyed with the IVs from the restored database
                if name == "akulavbox.db" && old_key.is_some() {
                    let s = Connection::open_with_flags(&dest, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
                    let mut st = s.prepare("SELECT id, iv_hex FROM files WHERE is_encrypted = 1")?;
                    ivs = Some(st.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?);
                }
                continue;
            }
            match old_key.filter(|_| app_entry.is_none() && name.ends_with(".enc")) {
                Some(old) if name.starts_with("private/") => {
                    // cookie files: the IV is their first 16 bytes
                    let mut b = read_n(&mut r, usize::try_from(len)?)?;
                    if b.len() >= 16 {
                        let iv: [u8; 16] = b[..16].try_into()?;
                        Rekey::new(&old, &local_key, &iv).apply(&mut b[16..]);
                    }
                    out.write_all(&b)?;
                }
                Some(old) => {
                    let iv = ivs.as_ref().and_then(|m| m.get(&base)).map(|h| iv_from_hex(h)).unwrap_or_default();
                    let mut k = Rekey::new(&old, &local_key, &iv);
                    pipe(&mut r, len, &mut out, |b| k.apply(b))?;
                }
                None => pipe(&mut r, len, &mut out, |_| {})?,
            }
            out.flush()?;
        }

        // the file must end exactly at the HMAC
        if r.left != 0 {
            anyhow::bail!("The backup file is damaged (extra data).");
        }
        let tag = r.mac.finalize().into_bytes();
        let mut f = std::fs::File::open(file)?;
        std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(size - 32))?;
        let theirs = read_n(&mut f, 32)?;
        if !subtle_eq(&theirs, &tag) {
            anyhow::bail!("The backup file is damaged or was changed (integrity check failed).");
        }
        if !stage.join("akulavbox.db").exists() {
            anyhow::bail!("The backup has no database.");
        }
        let m = manifest.unwrap_or(Value::Null);
        let mut apps: Vec<&str> = m["apps"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).filter(|a| app_ids().any(|i| i == *a)).collect())
            .unwrap_or_default();
        apps.sort_unstable();
        let ready = json!({
            "version": m["version"], "schema": m["schema"], "created_at": m["created_at"], "users": m["users"], "files": m["files"],
            "apps": apps, "staged_at": crate::util::now_iso(), "rekeyed": old_key.is_some(),
        });
        std::fs::write(stage.join("ready.json"), serde_json::to_string_pretty(&ready)?)?;
        let _ = std::fs::remove_file(stage.join(".staging"));
        Ok(ready)
    })();
    let mut p = progress();
    p.running = false;
    match &result {
        Ok(ready) => {
            p.step = "Ready".into();
            p.ready = Some(ready.clone());
        }
        Err(e) => {
            // a wrong passphrase or a full disk leaves an earlier staged restore alone
            if staged {
                let _ = std::fs::remove_dir_all(stage);
            }
            p.step.clear();
            p.error = Some(e.to_string());
        }
    }
    result
}

/// Constant-time comparison of two MACs.
fn subtle_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// --- the swap, at start ---

/// Windows refuses to rename a folder while anything has a file in it open; virus scanners and the
/// search indexer let go within seconds.
fn transient(e: &std::io::Error) -> bool {
    matches!(e.kind(), std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ResourceBusy) || e.raw_os_error() == Some(32)
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_tree(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

fn move_path(cfg: &Config, from: &Path, to: &Path) -> std::io::Result<()> {
    // check.js only: make one step fail as if a file were held open
    if let Ok(fail) = std::env::var("AKB_TEST_FAIL_MOVE")
        && from.strip_prefix(&cfg.storage_dir).is_ok_and(|r| r.to_string_lossy().replace('\\', "/") == fail)
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::ResourceBusy,
            format!("EBUSY: resource busy or locked, rename '{}'", from.display()),
        ));
    }
    let retry = std::env::var("AKB_SWAP_RETRY_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(30_000);
    let until = Instant::now() + Duration::from_millis(retry);
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut wait = 100;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::CrossesDevices => {
                // another drive or a mounted folder: copy, then remove
                copy_tree(from, to)?;
                return if from.is_dir() { std::fs::remove_dir_all(from) } else { std::fs::remove_file(from) };
            }
            Err(e) if transient(&e) && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(wait));
                wait = (wait * 2).min(2000);
            }
            Err(e) => return Err(e),
        }
    }
}

fn describe(cfg: &Config, e: &std::io::Error, from: &Path) -> String {
    let rel = from.strip_prefix(&cfg.storage_dir).map_or_else(|_| from.display().to_string(), |r| r.display().to_string());
    if transient(e) {
        return format!(
            "Couldn’t move {rel} ({e}): another program has it open. Make sure only one AkulavBox uses this storage folder, close Explorer windows inside it, and let antivirus or OneDrive finish scanning it, then restart."
        );
    }
    format!("Couldn’t move {rel}: {e}")
}

fn with_suffix(p: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", p.display()))
}

/// Called before the database opens: moves the current data aside and the staged restore into
/// place. On failure the old data stays (or is put back) and the reason is saved. An error is
/// returned only when the swap stopped half way, so the server must not start on incomplete data.
pub fn apply_pending(cfg: &Config) -> anyhow::Result<Option<Value>> {
    let stage = &cfg.import_dir;
    let Some(ready) = pending(cfg) else {
        // an import that died half way (server stopped while unpacking) only takes up space
        if stage.exists() && staging_by(cfg).is_none() {
            let _ = std::fs::remove_dir_all(stage);
        }
        return Ok(None);
    };
    let fail = |error: String| {
        tracing::error!("[backup] Couldn’t apply the staged restore: {error}");
        let _ = std::fs::write(
            stage.join("failed.json"),
            serde_json::to_string_pretty(&json!({ "error": error, "at": crate::util::now_iso() })).unwrap_or_default(),
        );
    };
    if let Some(other) = crate::instance::other_server(&cfg.storage_dir) {
        fail(format!(
            "Another AkulavBox (process {other}) is using this storage folder. Stop it, then start again. If none is running, delete {}.",
            cfg.storage_dir.join("akulavbox.pid").display()
        ));
        return Ok(None);
    }
    let journal_path = stage.join("swap.json");
    let mut journal = read_json(stage, "swap.json").unwrap_or_else(|| {
        let at = crate::util::now_iso().replace([':', '.'], "-");
        json!({ "aside": cfg.backups_dir.join(format!("pre-import-{at}")), "done": [] })
    });
    let aside = PathBuf::from(journal["aside"].as_str().unwrap_or_default());
    let mut done: Vec<String> =
        journal["done"].as_array().map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default();
    if done.is_empty() && !stage.join("akulavbox.db").exists() {
        fail("The staged backup has no database. Cancel the restore and import the backup again.".into());
        return Ok(None);
    }
    let cookies = cfg.private_dir.join("cookies");
    let db_name = cfg.db_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "akulavbox.db".into());
    let mut steps: Vec<(PathBuf, PathBuf)> = Vec::new();
    for s in ["", "-wal", "-shm"] {
        steps.push((with_suffix(&cfg.db_path, s), aside.join(format!("{db_name}{s}"))));
    }
    steps.push((cfg.users_dir.clone(), aside.join("users")));
    steps.push((cookies.clone(), aside.join("cookies")));
    steps.push((stage.join("akulavbox.db"), cfg.db_path.clone()));
    steps.push((stage.join("users"), cfg.users_dir.clone()));
    steps.push((stage.join("private").join("cookies"), cookies));
    // the apps' folders (backups from 4.0 on), each replaced as a whole
    for id in ready["apps"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|a| app_ids().any(|i| i == *a)) {
        steps.push((cfg.app_data_dir(id), aside.join("apps").join(id)));
        steps.push((stage.join("apps").join(id), cfg.app_data_dir(id)));
    }
    // Trove's database: set aside; the restored akulavbox.db carries Trove's tables, which move into a
    // new box/trove.db on start. Last, so journals of older restores keep their steps.
    for s in ["", "-wal", "-shm"] {
        steps.push((with_suffix(&cfg.trove_db_path, s), aside.join(format!("trove.db{s}"))));
    }
    let save = |done: &[String], journal: &mut Value| -> std::io::Result<()> {
        journal["done"] = json!(done);
        std::fs::write(&journal_path, journal.to_string())
    };
    if !done.is_empty() {
        tracing::warn!("[backup] Finishing a restore that was interrupted ({} of {} steps done)", done.len(), steps.len());
    }
    let mut i = done.len();
    let run = (|| -> Result<(), (std::io::Error, usize)> {
        save(&done, &mut journal).map_err(|e| (e, i))?;
        while i < steps.len() {
            let (from, to) = &steps[i];
            // a crash right after a rename, before the journal was written
            if !from.exists() {
                done.push(if to.exists() { "moved" } else { "skipped" }.into());
            } else {
                move_path(cfg, from, to).map_err(|e| (e, i))?;
                done.push("moved".into());
            }
            save(&done, &mut journal).map_err(|e| (e, i))?;
            i += 1;
        }
        Ok(())
    })();
    if let Err((e, at)) = run {
        let reason = describe(cfg, &e, &steps[at.min(steps.len() - 1)].0);
        // put back what already moved, newest first, so the server starts on the old data
        let undo = (|| -> std::io::Result<()> {
            while let Some(last) = done.last() {
                let k = done.len() - 1;
                if last == "moved" {
                    move_path(cfg, &steps[k].1, &steps[k].0)?;
                }
                done.pop();
                save(&done, &mut journal)?;
            }
            let _ = std::fs::remove_file(&journal_path);
            let _ = std::fs::remove_dir(&aside);
            Ok(())
        })();
        if let Err(e2) = undo {
            fail(format!(
                "{reason} Putting the old data back failed too ({e2}). Nothing is lost: it is in {} and {}. Fix the cause and start again; the restore carries on from where it stopped.",
                aside.display(),
                stage.display()
            ));
            anyhow::bail!("The restore stopped half way, so AkulavBox won’t start on incomplete data.");
        }
        fail(reason);
        return Ok(None);
    }
    std::fs::create_dir_all(&cfg.users_dir)?;
    // cached thumbnails belong to the old data
    let _ = std::fs::remove_dir_all(&cfg.thumbs_dir);
    std::fs::create_dir_all(&cfg.thumbs_dir)?;
    let _ = std::fs::remove_dir_all(stage);
    tracing::warn!(
        "[backup] Restored the backup from {} ({} accounts, {} files). The previous data is in {}",
        ready["created_at"].as_str().unwrap_or("?"),
        ready["users"],
        ready["files"],
        aside.display()
    );
    Ok(Some(json!({
        "version": ready["version"], "created_at": ready["created_at"], "users": ready["users"], "files": ready["files"], "previous": aside,
    })))
}
