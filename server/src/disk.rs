//! The server's disk: free space for uploads, backups and restores, and folder sizes.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct DiskSpace {
    pub total: u64,
    pub free: u64,
    pub used: u64,
}

pub fn space(dir: &Path) -> Option<DiskSpace> {
    let total = fs2::total_space(dir).ok()?;
    let free = fs2::available_space(dir).ok()?;
    let unreserved = fs2::free_space(dir).ok()?;
    Some(DiskSpace { total, free, used: total.saturating_sub(unreserved) })
}

/// Is there room for `bytes` more, keeping the configured reserve free?
///
/// Asked for every upload chunk, and asking the system costs milliseconds on some (Windows). So a
/// reading is reused for `FRESH`, but only while the disk is far from full: within `MARGIN` of the
/// limit every check asks again.
pub fn has_room_for(cfg: &crate::config::Config, bytes: u64) -> bool {
    has_room(&cfg.storage_dir, cfg.disk_reserve_bytes, bytes)
}

fn has_room(dir: &Path, reserve: u64, bytes: u64) -> bool {
    const FRESH: Duration = Duration::from_secs(2);
    const MARGIN: u64 = 1024 * 1024 * 1024;
    static LAST: Mutex<Option<(Instant, PathBuf, u64)>> = Mutex::new(None);

    let need = bytes.saturating_add(reserve);
    {
        let last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((at, d, free)) = last.as_ref()
            && d == dir
            && at.elapsed() < FRESH
            && *free >= need.saturating_add(MARGIN)
        {
            return true;
        }
    }
    let Ok(free) = fs2::available_space(dir) else { return true };
    *LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((Instant::now(), dir.to_path_buf(), free));
    free >= need
}

/// Bytes and files under a folder.
pub fn dir_size(dir: &Path) -> (u64, u64) {
    let mut bytes = 0;
    let mut files = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(e.path()),
                Ok(_) => {
                    if let Ok(m) = e.metadata() {
                        bytes += m.len();
                        files += 1;
                    }
                }
                Err(_) => {}
            }
        }
    }
    (bytes, files)
}

#[cfg(test)]
mod tests {
    use super::has_room;

    #[test]
    fn room_is_checked_again_near_the_limit() {
        let dir = std::env::temp_dir();
        assert!(has_room(&dir, 0, 1));
        // the reading just taken is plenty for 1 byte, but never stands in for a check near the limit
        assert!(!has_room(&dir, u64::MAX / 2, 1));
        assert!(!has_room(&dir, u64::MAX / 2, 1));
        assert!(has_room(&dir, 0, 1));
    }
}
