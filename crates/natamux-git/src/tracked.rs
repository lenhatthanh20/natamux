//! Which files of a worktree git tracks: those came from the repo, never from Natamux.

use std::collections::HashSet;
use std::path::Path;

use crate::exec::{GitError, git_bytes, git_stream_records};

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
    // A stream: the list of a large repository is over the 10 MB cap of one git output.
    let mut files: Vec<String> = Vec::new();
    git_stream_records(worktree, &args, &mut |name: &[u8]| {
        files.push(String::from_utf8_lossy(name).into_owned());
    })?;
    files.sort();
    files.dedup();
    let truncated = files.len() > limit;
    files.truncate(limit);
    Ok((files, truncated))
}

/// The tracked files of `worktree` with the id of the blob in the index (`git ls-files -s`: it
/// reads the index, not the files), at most `cap`; and whether more were left out. A submodule
/// is left out. An unmerged path gives its first stage.
pub fn staged_blobs(
    worktree: &Path,
    cap: usize,
) -> Result<(Vec<(String, String)>, bool), GitError> {
    let mut files: Vec<(String, String)> = Vec::new();
    let mut truncated = false;
    // A stream: 90,000 files are over the 10 MB cap of one git output (T-0438 B-E1).
    git_stream_records(
        worktree,
        &["ls-files", "-s", "-z"],
        &mut |record: &[u8]| {
            if truncated {
                return;
            }
            // `<mode> <oid> <stage>\t<path>`
            let Some(tab) = record.iter().position(|byte| *byte == b'\t') else {
                return;
            };
            let head = String::from_utf8_lossy(&record[..tab]);
            let mut fields = head.split(' ');
            let (Some(mode), Some(oid)) = (fields.next(), fields.next()) else {
                return;
            };
            let path = String::from_utf8_lossy(&record[tab + 1..]).into_owned();
            if mode == "160000" || files.last().is_some_and(|(last, _)| *last == path) {
                return;
            }
            if files.len() >= cap {
                truncated = true;
                return;
            }
            files.push((path, oid.to_string()));
        },
    )?;
    Ok((files, truncated))
}

#[cfg(test)]
#[path = "tracked_tests.rs"]
mod tests;
