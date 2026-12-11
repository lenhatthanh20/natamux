//! Go to File lists every file of a worktree. On a 100,000-file repository that git call takes a
//! while, so the list is kept per task while the index file and HEAD stay the same. A touch of
//! the task (its agent or a terminal changed files) drops it, so new files show up. A file made
//! outside Natamux moves neither: it shows once the list is `FILE_LIST_MAX_AGE_MS` old.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::SystemTime;

use natamux_git::exec::git_dirs;
use natamux_proto::workspaces::files::FileList;

use crate::shared::jobs::Clock;

pub const FILE_LIST_MAX_AGE_MS: i64 = 5 * 60_000;

/// What a list was read from: the index file's size and time, HEAD, and the branch HEAD names
/// (a commit moves the branch, not HEAD).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListKey {
    index: (u64, Option<SystemTime>),
    head: Vec<u8>,
    branch: Option<Vec<u8>>,
}

/// None when the git folder or its index cannot be read: such a list is not kept.
pub fn list_key(worktree: &Path) -> Option<ListKey> {
    let (git_dir, common) = git_dirs(worktree)?;
    let index = std::fs::metadata(git_dir.join("index")).ok()?;
    let head = std::fs::read(git_dir.join("HEAD")).ok()?;
    let branch = std::str::from_utf8(&head)
        .ok()
        .and_then(|text| text.trim_end().strip_prefix("ref: "))
        .and_then(|name| std::fs::read(common.join(name)).ok());
    Some(ListKey {
        index: (index.len(), index.modified().ok()),
        head,
        branch,
    })
}

/// A kept list, its key and when it was read.
type Kept = (ListKey, Arc<FileList>, i64);

/// The kept lists by task id. `epoch` moves on each forget, so a list read while a touch came in
/// is not kept.
pub struct KeptFiles {
    lists: Mutex<HashMap<String, Kept>>,
    epoch: AtomicU64,
    now: Clock,
}

impl KeptFiles {
    pub fn new(now: Clock) -> KeptFiles {
        KeptFiles {
            lists: Mutex::default(),
            epoch: AtomicU64::new(0),
            now,
        }
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    pub fn get(&self, task_id: &str, key: &ListKey) -> Option<Arc<FileList>> {
        let lists = self.lists();
        let (kept_key, list, read_at) = lists.get(task_id)?;
        let fresh = (self.now)() - read_at < FILE_LIST_MAX_AGE_MS;
        (fresh && kept_key == key).then(|| Arc::clone(list))
    }

    /// Keeps `list` when no forget came after `epoch` was read.
    pub fn keep(&self, task_id: &str, key: ListKey, list: Arc<FileList>, epoch: u64) {
        let mut lists = self.lists();
        if self.epoch() == epoch {
            lists.insert(task_id.to_string(), (key, list, (self.now)()));
        }
    }

    pub fn forget(&self, task_id: &str) {
        let mut lists = self.lists();
        self.epoch.fetch_add(1, Ordering::SeqCst);
        lists.remove(task_id);
    }

    fn lists(&self) -> MutexGuard<'_, HashMap<String, Kept>> {
        self.lists
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}
