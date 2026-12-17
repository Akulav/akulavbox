//! Full backups and the storage check from the command line, for servers without a browser handy or
//! backups too big to upload through one:
//!
//!   akulavbox backup export <file.akbx>      passphrase from AKB_PASSPHRASE
//!   akulavbox backup import <file.akbx>      stages it; the next start applies it
//!   akulavbox backup check [--fix]           files on disk vs. the database
//!
//! Uses the same .env and STORAGE_DIR as the server. It never swaps a staged restore in (the server
//! does that on start), so it may run next to a running server; stop or restart the server after an
//! import.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, bail};
use serde_json::Value;

use crate::config::Config;
use crate::db::Db;

const USAGE: &str = "Usage: akulavbox backup export <file> | import <file> | check [--fix]   (AKB_PASSPHRASE for export and import)";

fn gb(b: f64) -> String {
    format!("{:.2} GB", b / 1024f64.powi(3))
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// Prints `line()` every two seconds until the work ends.
fn ticker(line: impl Fn() -> String + Send + 'static) -> impl Drop {
    struct Stop(Arc<AtomicBool>);
    impl Drop for Stop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    std::thread::spawn(move || {
        while !flag.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_secs(2));
            if !flag.load(Ordering::Relaxed) {
                print!("\r{}   ", line());
                let _ = std::io::Write::flush(&mut std::io::stdout());
            }
        }
    });
    Stop(stop)
}

pub fn run(cfg: &Config, args: &[String]) -> anyhow::Result<()> {
    let pass = std::env::var("AKB_PASSPHRASE").unwrap_or_default();
    match (args.first().map(String::as_str), args.get(1)) {
        (Some("export"), Some(file)) => export(cfg, &PathBuf::from(file), &pass),
        (Some("import"), Some(file)) => import(cfg, &PathBuf::from(file), &pass),
        (Some("check"), _) => check(cfg, args.iter().any(|a| a == "--fix")),
        _ => bail!(USAGE),
    }
}

fn open_db(cfg: &Config) -> anyhow::Result<Db> {
    let (conn, _) = crate::db::open(cfg)?;
    Ok(Db::new(conn))
}

fn export(cfg: &Config, file: &Path, pass: &str) -> anyhow::Result<()> {
    if super::export::check_passphrase(pass).is_err() {
        bail!("Set AKB_PASSPHRASE to a passphrase of at least 8 characters.");
    }
    let db = open_db(cfg)?;
    let est = super::format::estimate(cfg, &db.lock())?;
    let total = num(&est["bytes"]);
    println!("Exporting about {} ({} files)…", gb(total), est["files"]);
    let done = Arc::new(AtomicU64::new(0));
    let seen = Arc::clone(&done);
    let _tick = ticker(move || format!("{:.0}%", seen.load(Ordering::Relaxed) as f64 / total.max(1.0) * 100.0));
    let out = std::fs::File::create(file).with_context(|| format!("Couldn’t write {}", file.display()))?;
    let out = super::export::write(cfg, &db, pass, std::io::BufWriter::new(out), &done)?;
    out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    let size = std::fs::metadata(file)?.len();
    println!("\rSaved {} ({})", file.display(), gb(size as f64));
    Ok(())
}

fn import(cfg: &Config, file: &Path, pass: &str) -> anyhow::Result<()> {
    let _tick = ticker(|| {
        let p = super::restore::STATE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        format!("{} {:.0}%", p.step, p.done as f64 / (p.total.max(1)) as f64 * 100.0)
    });
    let r = super::restore::stage(cfg, file, pass, crate::db::migrations::latest())?;
    let rekeyed = if r["rekeyed"].as_bool() == Some(true) { " (re-encrypted for this server’s key)" } else { "" };
    println!("\rReady: {} accounts and {} files from {}{rekeyed}.", r["users"], r["files"], crate::js::string(r.get("created_at")));
    println!("Restart the server to apply it. The current data is kept in data/backups/pre-import-*.");
    println!("If the Admin page still says “Ready to restore” afterwards, it shows why the swap failed.");
    Ok(())
}

fn check(cfg: &Config, fix: bool) -> anyhow::Result<()> {
    let db = open_db(cfg)?;
    let c = db.lock();
    let r = crate::trove::maintenance::scan(cfg, &c)?;
    let len = |k: &str| r[k].as_array().map_or(0, Vec::len);
    println!(
        "On disk: {} files, {}. In the database: {} files, {}.",
        r["disk_files"],
        gb(num(&r["disk_bytes"])),
        r["db_files"],
        gb(num(&r["db_bytes"]))
    );
    println!(
        "Not in the database: {} ({}), {} recoverable. Missing on disk: {}. Usage counters off: {}.",
        len("orphans"),
        gb(num(&r["orphan_bytes"])),
        r["recoverable"],
        len("missing"),
        len("usage")
    );
    for u in r["usage"].as_array().into_iter().flatten() {
        println!("  {}: recorded {}, actually {}", crate::js::string(u.get("username")), gb(num(&u["recorded"])), gb(num(&u["actual"])));
    }
    if fix {
        println!("Fixed: {}", crate::trove::maintenance::clean(cfg, &c, true, true, true)?);
    } else if len("orphans") + len("missing") + len("usage") > 0 {
        println!("Run with --fix to clean up.");
    }
    Ok(())
}
