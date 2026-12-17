//! Writing a full backup: every account, password hash, setting, album, playlist and file, plus the
//! apps' data (apps/<app>/…), in one passphrase-protected .akbx file. See format.rs for the layout.

use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use ctr::cipher::StreamCipher;
use flate2::Compression;
use flate2::write::GzEncoder;
use hmac::{Hmac, Mac};
use rusqlite::{Connection, OpenFlags};
use serde_json::json;
use sha2::Sha256;

use super::format::{self, END, SCRYPT, entry_header};
use crate::config::Config;
use crate::db::Db;
use crate::trove::crypto::Ctr;

/// The smallest passphrase a backup accepts (in UTF-16 units, as the page counts them).
pub const PASSPHRASE_MIN: usize = 8;

pub fn check_passphrase(p: &str) -> Result<(), &'static str> {
    if p.encode_utf16().count() < PASSPHRASE_MIN { Err("Use a passphrase of at least 8 characters.") } else { Ok(()) }
}

/// Encrypts and authenticates everything written through it.
struct Sealer<W: Write> {
    out: W,
    cipher: Ctr,
    mac: Hmac<Sha256>,
    buf: Vec<u8>,
}

impl<W: Write> Sealer<W> {
    fn put(&mut self, data: &[u8]) -> std::io::Result<()> {
        self.buf.clear();
        self.buf.extend_from_slice(data);
        self.cipher.apply_keystream(&mut self.buf);
        self.mac.update(&self.buf);
        self.out.write_all(&self.buf)
    }

    /// Stream `len` bytes of `src` (zero-filled if it shrank while reading, to keep entries aligned).
    fn copy(&mut self, src: &mut impl Read, len: u64, progress: &AtomicU64) -> std::io::Result<()> {
        let mut chunk = vec![0u8; 256 * 1024];
        let mut left = len;
        while left > 0 {
            let want = usize::try_from(left.min(chunk.len() as u64)).unwrap_or(chunk.len());
            let n = match src.read(&mut chunk[..want])? {
                0 => {
                    chunk[..want].fill(0);
                    want
                }
                n => n,
            };
            self.put(&chunk[..n])?;
            left -= n as u64;
            progress.fetch_add(n as u64, Ordering::Relaxed);
        }
        Ok(())
    }

    fn finish(mut self) -> std::io::Result<W> {
        let tag = self.mac.finalize().into_bytes();
        self.out.write_all(&tag)?;
        self.out.flush()?;
        Ok(self.out)
    }
}

/// Gzip a file (level 9) next to itself, returning the new path.
fn gzip_file(src: &Path) -> std::io::Result<std::path::PathBuf> {
    let dest = src.with_extension("db.gz");
    let mut enc = GzEncoder::new(std::fs::File::create(&dest)?, Compression::new(9));
    std::io::copy(&mut std::fs::File::open(src)?, &mut enc)?;
    enc.finish()?;
    Ok(dest)
}

/// Write a complete, encrypted backup to `out`. `progress` counts file bytes as they go out.
pub fn write<W: Write>(cfg: &Config, db: &Db, passphrase: &str, out: W, progress: &AtomicU64) -> anyhow::Result<W> {
    check_passphrase(passphrase).map_err(anyhow::Error::msg)?;
    let salt: [u8; 16] = crate::util::random_bytes();
    let iv: [u8; 16] = crate::util::random_bytes();
    let keys = format::derive_keys(passphrase, &salt, SCRYPT)?;
    let header = json!({
        "app": crate::NAME, "version": crate::VERSION, "created_at": crate::util::now_iso(),
        "salt": hex::encode(salt), "iv": hex::encode(iv),
        "scrypt": { "N": SCRYPT.n, "r": SCRYPT.r, "p": SCRYPT.p }, "check": format::check_value(&keys.mac),
    })
    .to_string();
    let mut head = format::MAGIC.to_vec();
    head.extend_from_slice(&u32::try_from(header.len())?.to_be_bytes());
    head.extend_from_slice(header.as_bytes());
    let mut out = out;
    out.write_all(&head)?;
    let mut mac = format::mac(&keys.mac);
    mac.update(&head);
    let mut s = Sealer { out, cipher: crate::trove::crypto::ctr_at(&keys.enc, &iv, 0), mac, buf: Vec::new() };

    std::fs::create_dir_all(&cfg.temp_dir)?;
    let tmp = cfg.temp_dir.join(format!("export-{}.db", crate::util::random_hex(6)));
    let cleanup = |p: &Path| {
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(p.with_extension("db.gz"));
    };
    let result = (|| -> anyhow::Result<()> {
        // Trove's tables go back into the snapshot: a backup keeps the format every version reads, and a
        // restore moves them out again on start
        let files = {
            let live = db.lock();
            format::snapshot(&live, &tmp)?;
            crate::db::trove::merge_for_backup(&live, &tmp)?;
            format::list_data(cfg, &live)?
        };
        let (schema, users, file_rows) = {
            let snap = Connection::open_with_flags(&tmp, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let schema: i64 = snap.query_row("PRAGMA user_version", [], |r| r.get(0))?;
            let (u, f): (i64, i64) =
                snap.query_row("SELECT (SELECT COUNT(*) FROM users), (SELECT COUNT(*) FROM files)", [], |r| Ok((r.get(0)?, r.get(1)?)))?;
            (schema, u, f)
        };
        let data_bytes: u64 = files.iter().map(|f| f.size).sum();
        let manifest = json!({
            "app": crate::NAME, "version": crate::VERSION, "schema": schema, "created_at": crate::util::now_iso(),
            "users": users, "files": file_rows, "data_files": files.len(), "data_bytes": data_bytes,
            "master_key": String::from_utf8_lossy(&cfg.master_key),
            // the apps whose folders this backup replaces on restore
            "apps": crate::apps::app_ids().collect::<Vec<_>>(),
        });
        let manifest = crate::http::gzip(manifest.to_string().as_bytes(), 9);
        s.put(&entry_header("manifest.json", true, manifest.len() as u64))?;
        s.put(&manifest)?;

        let none = AtomicU64::new(0);
        let gz = gzip_file(&tmp)?;
        let _ = std::fs::remove_file(&tmp);
        let len = std::fs::metadata(&gz)?.len();
        s.put(&entry_header("akulavbox.db", true, len))?;
        s.copy(&mut std::fs::File::open(&gz)?, len, &none)?;
        let _ = std::fs::remove_file(&gz);

        // the apps' databases, each a consistent snapshot (another connection may be writing)
        for d in format::list_apps(cfg).1 {
            let Ok(src) = Connection::open(&d.path) else { continue };
            if format::snapshot(&src, &tmp).is_err() {
                continue; // deleted since the listing
            }
            drop(src);
            let gz = gzip_file(&tmp)?;
            let _ = std::fs::remove_file(&tmp);
            let len = std::fs::metadata(&gz)?.len();
            s.put(&entry_header(&d.name, true, len))?;
            s.copy(&mut std::fs::File::open(&gz)?, len, &none)?;
            let _ = std::fs::remove_file(&gz);
        }

        for f in files {
            let Ok(mut src) = std::fs::File::open(&f.path) else { continue }; // deleted since the listing
            let len = src.metadata()?.len();
            s.put(&entry_header(&f.name, false, len))?;
            s.copy(&mut src, len, progress)?;
        }
        s.put(&[END])?;
        Ok(())
    })();
    cleanup(&tmp);
    result?;
    Ok(s.finish()?)
}
