//! The server's disk: free space for uploads, backups and restores, and folder sizes.

use std::path::Path;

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
pub fn has_room_for(cfg: &crate::config::Config, bytes: u64) -> bool {
    space(&cfg.storage_dir).is_none_or(|d| d.free >= bytes.saturating_add(cfg.disk_reserve_bytes))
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
