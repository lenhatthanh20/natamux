//! The scan of the task folder for files added or edited by hand, in three steps so the disk part
//! runs with no store lock: `folder_job` (under the lock, cheap), `FolderJob::run` (no lock, no
//! store state) and `apply_folder` (under the lock, reloads only the files that changed).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{LIST_CHECK_MS, TaskSync};
use crate::task_files::{FileStat, list_task_ids, same_stat, stat_file, task_file_path};

/// What a disk pass needs: a copy of the state, so it never touches the store.
pub struct FolderJob {
    data_dir: PathBuf,
    now: i64,
    /// The stat of each file as this service last wrote or read it.
    known: HashMap<String, Option<FileStat>>,
    /// Tasks a writer held when the snapshot was made: not looked at.
    held: HashSet<String>,
    running: Arc<AtomicBool>,
}

impl Drop for FolderJob {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

/// The result of a disk pass.
pub struct FolderFound {
    now: i64,
    /// Every file looked at, in folder order, and whether it is new or changed.
    listed: Vec<(String, bool)>,
}

impl FolderJob {
    /// Lists the folder and stats the files. Takes no lock.
    pub fn run(&self) -> FolderFound {
        let mut found = FolderFound {
            now: self.now,
            listed: Vec::new(),
        };
        let ids = match list_task_ids(&self.data_dir) {
            Ok(ids) => ids,
            Err(error) => {
                eprintln!("Could not read the task folder: {error}");
                return found;
            }
        };
        for id in ids {
            if self.held.contains(&id) {
                continue;
            }
            let known = self.known.get(&id).copied().flatten();
            // A stat that fails is left to the reload, which logs it as before.
            let changed = match stat_file(&task_file_path(&self.data_dir, &id)) {
                Ok(stat) => stat.is_some() && !same_stat(stat, known),
                Err(_) => true,
            };
            found.listed.push((id, changed));
        }
        found
    }
}

impl TaskSync {
    /// The files of the task folder, and files added by hand, every two seconds at most.
    pub fn check_folder(&mut self) {
        if let Some(job) = self.folder_job() {
            let found = job.run();
            self.apply_folder(found);
        }
    }

    /// A disk pass, when one is due and none runs. The caller runs it with the lock let go and
    /// gives its result to `apply_folder`. None: use the state as it is.
    pub fn folder_job(&mut self) -> Option<FolderJob> {
        let now = (self.clock)();
        if !self.started || now - self.folder_checked_at < LIST_CHECK_MS {
            return None;
        }
        if self.folder_running.swap(true, Ordering::SeqCst) {
            return None;
        }
        self.folder_checked_at = now;
        let mut known = HashMap::new();
        let mut held = HashSet::new();
        for (id, slot) in &self.slots {
            if slot.busy() {
                held.insert(id.clone());
            } else {
                known.insert(id.clone(), slot.stat());
            }
        }
        Some(FolderJob {
            data_dir: self.data_dir().to_path_buf(),
            now,
            known,
            held,
            running: Arc::clone(&self.folder_running),
        })
    }

    /// Reloads the files a pass found new or changed. A task a writer holds now is skipped, and
    /// `reload` stats again and compares with the stat of the slot, so a file the daemon wrote
    /// since the snapshot is not read back over its newer text.
    pub fn apply_folder(&mut self, found: FolderFound) {
        for (id, changed) in found.listed {
            // A file added by hand that cannot be read still holds its id.
            self.lookups.note_id(&id);
            if self.writing(&id) {
                continue;
            }
            self.checked_at.insert(id.clone(), found.now);
            if changed {
                self.try_reload(&id);
            }
        }
    }
}

#[cfg(test)]
#[path = "task_sync_scan_tests.rs"]
mod tests;
