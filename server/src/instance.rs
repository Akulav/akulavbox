//! data/akulavbox.pid names the server that is using this storage folder. A second copy started on the
//! same folder (a leftover window, a service plus a manual start) must not swap a restore in under the
//! running one.

use std::path::{Path, PathBuf};

use serde_json::json;

fn pid_file(storage_dir: &Path) -> PathBuf {
    storage_dir.join("akulavbox.pid")
}

/// True when a process with this id exists.
pub fn alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let pid = sysinfo::Pid::from_u32(pid);
    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[pid]), false);
    sys.process(pid).is_some()
}

/// The id of another live server on this storage folder.
pub fn other_server(storage_dir: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(pid_file(storage_dir)).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let pid = u32::try_from(v.get("pid")?.as_u64()?).ok()?;
    (pid != std::process::id() && alive(pid)).then_some(pid)
}

pub fn claim(storage_dir: &Path, port: u16) {
    if let Some(other) = other_server(storage_dir) {
        tracing::warn!("another AkulavBox (process {other}) uses this storage folder too. Two servers on one folder can damage data.");
        return;
    }
    let body = json!({ "pid": std::process::id(), "port": port, "started_at": crate::util::now_iso() });
    // read-only storage: nothing to guard
    let _ = std::fs::write(pid_file(storage_dir), body.to_string());
}

pub fn release(storage_dir: &Path) {
    let file = pid_file(storage_dir);
    let ours = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("pid").and_then(serde_json::Value::as_u64))
        == Some(u64::from(std::process::id()));
    if ours {
        let _ = std::fs::remove_file(file);
    }
}
