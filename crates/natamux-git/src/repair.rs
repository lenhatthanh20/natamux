//! A repository that lost git objects (a lost pack, a cut fetch): finding a start commit git
//! cannot read, downloading a branch again with `fetch --refetch`, and one fetch per repository at
//! a time. A plain fetch does not bring lost objects back: git tells the server it has every
//! commit a ref points at, so the server never sends them again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use natamux_core::js::js_trim;

use crate::egress::{RemoteOp, git_remote};
use crate::exec::{GitError, checked_ref, git, git_dirs};

/// A refetch downloads the whole history of a branch again: minutes for a big repository.
pub const REPAIR_TIMEOUT: Duration = Duration::from_secs(30 * 60);

// What git says when an object it needs is not in the repository. Compared in lower case.
const MISSING_OBJECT_TEXTS: [&str; 8] = [
    "unable to read tree",
    "bad tree object",
    "bad object",
    "cannot read object",
    "unable to read sha1 file",
    "could not parse object",
    "did not send all necessary objects",
    "unresolved deltas",
];

/// True when git's error text says an object is missing from the repository.
pub fn missing_objects(text: &str) -> bool {
    let text = text.to_lowercase();
    MISSING_OBJECT_TEXTS
        .iter()
        .any(|known| text.contains(known))
}

/// True when git can read the root tree of `rev`. False for a commit whose files were lost, and
/// for a name git does not know.
pub fn tree_readable(repo: &Path, rev: &str) -> bool {
    let Ok(rev) = checked_ref(rev) else {
        return false;
    };
    let tree = format!("{rev}^{{tree}}");
    git(repo, &["cat-file", "-e", &tree], None, &[]).is_ok()
}

/// True when the repository is a partial clone: git fetches missing objects when it needs them.
pub fn is_partial_clone(repo: &Path) -> bool {
    let key = ["config", "--get", "extensions.partialclone"];
    git(repo, &key, None, &[]).is_ok_and(|name| !js_trim(&name).is_empty())
}

/// Downloads branch `branch` of `remote` again, with all its history, into
/// `refs/remotes/<remote>/<branch>`. Waits for the other fetches of the repository.
pub fn refetch_branch(repo: &Path, remote: &str, branch: &str) -> Result<(), GitError> {
    let (remote, branch) = (checked_ref(remote)?, checked_ref(branch)?);
    let local = format!("refs/remotes/{remote}/{branch}");
    // A name such as `*` or `a:b` would make another refspec.
    git(repo, &["check-ref-format", &local], None, &[])
        .map_err(|_| GitError(format!("git ref refused: {local:?}")))?;
    let refspec = format!("+refs/heads/{branch}:{local}");
    let args = |to: &str, _: bool| {
        [
            "fetch",
            "--refetch",
            "--no-tags",
            "--quiet",
            to,
            refspec.as_str(),
        ]
        .map(str::to_string)
        .to_vec()
    };
    with_fetch_lock(repo, || {
        git_remote(
            repo,
            RemoteOp::Fetch,
            remote,
            &args,
            Some(REPAIR_TIMEOUT),
            &[],
        )
    })
    .map(|_| ())
}

type Locks = Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>;

static FETCH_LOCKS: OnceLock<Locks> = OnceLock::new();

/// The lock of the repository of `cwd`: the same for the main checkout and every worktree, since
/// they share one object store.
pub(crate) fn fetch_lock_of(cwd: &Path) -> Arc<Mutex<()>> {
    let common = git_dirs(cwd).map_or_else(|| cwd.to_path_buf(), |(_, common)| common);
    let key = common.canonicalize().unwrap_or(common);
    let locks = FETCH_LOCKS.get_or_init(Mutex::default);
    let mut locks = locks.lock().unwrap_or_else(PoisonError::into_inner);
    Arc::clone(locks.entry(key).or_default())
}

/// Runs `work` while no other fetch of Natamux runs in the same repository. Git that people or
/// agents run in a terminal is not held.
pub fn with_fetch_lock<T>(cwd: &Path, work: impl FnOnce() -> T) -> T {
    let lock = fetch_lock_of(cwd);
    let _held = lock.lock().unwrap_or_else(PoisonError::into_inner);
    work()
}

#[cfg(test)]
#[path = "repair_tests.rs"]
mod tests;
