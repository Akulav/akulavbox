//! The data folder's layout, and the move of an older one into it. Runs at start, before anything
//! opens a file.
//!
//! Since 4.0 every app keeps its files in its own folder: AkulavBox in box/, Tick in tasks/. Shared
//! state (the accounts database, backups, temp, tools) stays at the top. Before 4.0, users/, thumbs/
//! and private/ were at the top: they are renamed into box/, which is instant on the same drive. A
//! folder that can't be moved (a mount, a file held open on Windows, a second server on the same
//! folder) keeps being used where it is, and a note says why.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct LayoutNote {
    pub warn: bool,
    pub text: String,
}

pub struct Layout {
    pub box_dir: PathBuf,
    pub users_dir: PathBuf,
    pub thumbs_dir: PathBuf,
    /// Per-user secrets for link downloads (sign-in cookies), encrypted with MASTER_KEY.
    pub private_dir: PathBuf,
    pub notes: Vec<LayoutNote>,
}

/// `do_move: false` is for command-line tools next to a live server: they never move anything.
pub fn prepare(storage_dir: &Path, do_move: bool) -> Layout {
    let box_dir = storage_dir.join("box");
    let mut notes = Vec::new();
    let mut place = |name: &str| -> PathBuf {
        let now = box_dir.join(name);
        let old = storage_dir.join(name);
        if now.exists() || !old.exists() {
            return now;
        }
        if !do_move {
            return old;
        }
        if crate::instance::other_server(storage_dir).is_some() {
            notes.push(LayoutNote {
                warn: true,
                text: format!("{} was not moved to {}: another server uses this data folder.", old.display(), now.display()),
            });
            return old;
        }
        let moved = std::fs::create_dir_all(&box_dir).and_then(|()| std::fs::rename(&old, &now));
        match moved {
            Ok(()) => {
                notes.push(LayoutNote { warn: false, text: format!("Moved {} to {}.", old.display(), now.display()) });
                now
            }
            Err(e) => {
                notes.push(LayoutNote {
                    warn: true,
                    text: format!(
                        "Couldn’t move {} to {} ({e}); it stays where it is. Stop the server and move it by hand to finish the change.",
                        old.display(),
                        now.display()
                    ),
                });
                old
            }
        }
    };
    let users_dir = place("users");
    let thumbs_dir = place("thumbs");
    let private_dir = place("private");
    Layout { box_dir, users_dir, thumbs_dir, private_dir, notes }
}
