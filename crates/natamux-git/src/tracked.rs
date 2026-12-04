//! Which files of a worktree git tracks: those came from the repo, never from Natamux.

use std::collections::HashSet;
use std::path::Path;

use crate::exec::{GitError, git_bytes};

/// The ones of `paths` (relative, with `/`) that git tracks in `worktree`. A folder in `paths`
/// gives the tracked files under it.
pub fn tracked_paths(worktree: &Path, paths: &[String]) -> Result<HashSet<String>, GitError> {
    if paths.is_empty() {
        return Ok(HashSet::new());
    }
    let mut args = vec!["ls-files", "-z", "--full-name", "--"];
    args.extend(paths.iter().map(String::as_str));
    let out = git_bytes(worktree, &args)?;
    Ok(out
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect())
}

/// The files of `worktree` for Open a file by name: the tracked ones and the new ones git would
/// add (so no ignored file), sorted, at most `limit`; and whether more were left out.
pub fn list_files(worktree: &Path, limit: usize) -> Result<(Vec<String>, bool), GitError> {
    let args = [
        "ls-files",
        "-z",
        "--cached",
        "--others",
        "--exclude-standard",
    ];
    let out = git_bytes(worktree, &args)?;
    let mut files: Vec<String> = out
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect();
    files.sort();
    files.dedup();
    let truncated = files.len() > limit;
    files.truncate(limit);
    Ok((files, truncated))
}

#[cfg(test)]
#[path = "tracked_tests.rs"]
mod tests;
