//! Writes the commit-graph file after a fetch, so `git log --topo-order` on a big history does
//! not parse every commit again.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::Duration;

use crate::exec::{git, git_dirs};

const WRITE_TIMEOUT: Duration = Duration::from_secs(600);

static RUNNING: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();

/// Held while one write runs for a repository. Dropping it frees the repository.
struct Claim(PathBuf);

impl Drop for Claim {
    fn drop(&mut self) {
        running().remove(&self.0);
    }
}

fn running() -> std::sync::MutexGuard<'static, HashSet<PathBuf>> {
    RUNNING
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

// One key for the main checkout and all its worktrees: they share one object store.
fn claim(cwd: &Path) -> Option<Claim> {
    let common = git_dirs(cwd).map_or_else(|| cwd.to_path_buf(), |(_, common)| common);
    let key = common.canonicalize().unwrap_or(common);
    // The claim is made only after the lock is free again and only when the key is new: a
    // claim that is dropped takes the lock and frees the key.
    let is_new = running().insert(key.clone());
    is_new.then(|| Claim(key))
}

/// Starts `git commit-graph write --reachable` on a thread. A write that already runs for the
/// repository is not doubled. A failure is dropped: the file is only a speed-up.
pub(crate) fn write_in_background(cwd: &Path) {
    let Some(claim) = claim(cwd) else {
        return;
    };
    let cwd = cwd.to_path_buf();
    let _ = thread::Builder::new()
        .name("commit-graph".into())
        .spawn(move || {
            let _claim = claim;
            write_now(&cwd);
        });
}

fn write_now(cwd: &Path) {
    let args = ["commit-graph", "write", "--reachable"];
    let _ = git(cwd, &args, Some(WRITE_TIMEOUT), &[]);
}

#[cfg(test)]
#[path = "graph_commit_graph_tests.rs"]
mod tests;
