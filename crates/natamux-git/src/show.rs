//! What one commit changed, as `git show` prints it.

use std::path::Path;
use std::time::Duration;

use natamux_proto::workspaces::changes::{CommitPatch, MAX_FILE_BYTES};

use crate::exec::{GitError, git};

/// Runs only on a click; a big commit can take a while.
const SHOW_TIMEOUT: Duration = Duration::from_secs(30);

/// The full or short hash of a commit, not a name or an option of git.
pub fn is_hash(text: &str) -> bool {
    (7..=64).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// The commit, its changed files and its patch. The programs a repository can set for diffs and
/// signatures do not run.
pub fn show_commit(worktree: &Path, hash: &str) -> Result<CommitPatch, GitError> {
    if !is_hash(hash) {
        return Err(GitError(format!("git commit refused: {hash:?}")));
    }
    let commit = format!("{hash}^{{commit}}");
    let args = [
        "show",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--no-show-signature",
        "--stat",
        "--patch",
        &commit,
        "--",
    ];
    let mut patch = git(worktree, &args, Some(SHOW_TIMEOUT), &[])?;
    let limit = usize::try_from(MAX_FILE_BYTES).unwrap_or(usize::MAX);
    let truncated = patch.len() > limit;
    if truncated {
        let mut end = limit;
        while !patch.is_char_boundary(end) {
            end -= 1;
        }
        patch.truncate(end);
    }
    Ok(CommitPatch { patch, truncated })
}

#[cfg(test)]
#[path = "show_tests.rs"]
mod tests;
