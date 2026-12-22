//! The work of a whole branch: the files of a worktree that differ from the commit where its
//! branch left its base, committed or not, with the files git does not track yet.

use std::collections::HashMap;
use std::path::Path;

use natamux_proto::workspaces::changes::ChangeStatus;
use natamux_proto::workspaces::workspace::ChangeEntry;

use crate::changes::{
    apply_line_counts, entry, locale_sort_key, parse_status, read_status, status_from_codes,
};
use crate::diff_stat::{MAX_PATHSPEC_BYTES, numstat, paths_in_both};
use crate::exec::{GitError, checked_ref, git};
use crate::numstat::{LineCounts, NumstatRecord, parse_numstat_z};

/// The commit where the branch of `worktree` left `base`. Asked by itself, not with
/// `git diff --merge-base`: that needs git 2.30, and a diff cannot say why it refused.
pub fn merge_base(worktree: &Path, base: &str) -> Result<String, GitError> {
    let base = checked_ref(base)?;
    let args = ["merge-base", "--all", "HEAD", base];
    let found = git(worktree, &args, None, &[]).map_err(|error| {
        let detail = error.0.trim();
        GitError(format!(
            "Git found no commit where this branch left {base}. {detail}"
        ))
    })?;
    let commits: Vec<&str> = found.split_whitespace().collect();
    match commits.as_slice() {
        [commit] => Ok((*commit).to_string()),
        _ => Err(GitError(format!(
            "This branch has more than one merge base with {base}, so the whole branch cannot be \
             compared. Merge {base} into the branch and refresh"
        ))),
    }
}

/// The files of a worktree that differ from the commit `from`, sorted by path, with the lines of
/// each. Untracked files are in it: git's own diff against a commit leaves them out.
pub fn list_branch_changes(worktree: &Path, from: &str) -> Result<Vec<ChangeEntry>, GitError> {
    // The status does not need the diffs, so the git calls overlap.
    let (status, tracked) = std::thread::scope(|scope| {
        let tracked = scope.spawn(|| read_tracked(worktree, from));
        (read_status(worktree), tracked.join())
    });
    let mut all = tracked.unwrap_or_else(|_| Err(GitError("git diff failed".into())))?;
    for change in parse_status(&status?) {
        let is_conflict = change.status == ChangeStatus::Conflict;
        if !is_conflict && change.status != ChangeStatus::Untracked {
            continue;
        }
        match all.get_mut(&change.path) {
            Some(known) if is_conflict => known.status = ChangeStatus::Conflict,
            // Git has it as deleted, but a new file that is not tracked took its place.
            Some(known) => {
                known.status = ChangeStatus::Modified;
                known.added = None;
                known.removed = None;
            }
            None => {
                all.insert(change.path.clone(), change);
            }
        }
    }
    let counts = |change: &ChangeEntry| LineCounts {
        added: change.added,
        removed: change.removed,
    };
    let tracked: HashMap<String, LineCounts> = all
        .iter()
        .map(|(path, change)| (path.clone(), counts(change)))
        .collect();
    let mut entries: Vec<ChangeEntry> = all.into_values().collect();
    entries.sort_by_cached_key(|change| locale_sort_key(&change.path));
    Ok(apply_line_counts(worktree, entries, &tracked))
}

/// The tracked files that differ from `from`, by path. Three diffs that walk no tree, as
/// `read_diff_stat` says.
fn read_tracked(worktree: &Path, from: &str) -> Result<HashMap<String, ChangeEntry>, GitError> {
    let staged = raw_diff(worktree, &["--cached", from], &[])?;
    let changed = raw_diff(worktree, &[], &[])?;
    let records: Vec<NumstatRecord> = staged
        .iter()
        .map(|change| NumstatRecord {
            path: change.path.clone(),
            old_path: change.original_path.clone(),
            counts: LineCounts::default(),
        })
        .collect();
    let changed_paths: HashMap<String, LineCounts> = changed
        .iter()
        .map(|change| (change.path.clone(), LineCounts::default()))
        .collect();
    let in_both = paths_in_both(&records, &changed_paths, MAX_PATHSPEC_BYTES);
    let by_path = |change: ChangeEntry| (change.path.clone(), change);
    let mut all: HashMap<String, ChangeEntry> =
        staged.into_iter().chain(changed).map(by_path).collect();
    for path in in_both.iter().flatten() {
        all.remove(path);
    }
    for chunk in &in_both {
        let exact = raw_diff(worktree, &[from], chunk)?;
        all.extend(exact.into_iter().map(by_path));
    }
    Ok(all)
}

fn raw_diff(
    worktree: &Path,
    args: &[&str],
    paths: &[String],
) -> Result<Vec<ChangeEntry>, GitError> {
    // `-M` finds renames even when the user's git config turns them off.
    let mut all = vec!["--raw", "-M"];
    all.extend_from_slice(args);
    Ok(parse_raw_numstat(&numstat(worktree, &all, paths)?))
}

/// Takes the text up to the next NUL off `rest`.
fn next_item<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let text = *rest;
    let (item, after) = text.split_once('\0')?;
    *rest = after;
    Some(item)
}

/// Reads `git diff --raw --numstat -z`: first every raw record (`:<modes> <blobs> <status>` and
/// the path, or the old and the new path of a rename), then the numstat records.
pub(crate) fn parse_raw_numstat(output: &str) -> Vec<ChangeEntry> {
    let mut rest = output;
    let mut entries = Vec::new();
    while rest.starts_with(':') {
        let (Some(head), Some(first)) = (next_item(&mut rest), next_item(&mut rest)) else {
            break;
        };
        // The status can have a score after its letter, as in `R100`.
        let code = head.rsplit(' ').next().unwrap_or_default();
        let letter = code.chars().next().unwrap_or('M');
        let second = if matches!(letter, 'R' | 'C') {
            next_item(&mut rest)
        } else {
            None
        };
        let status = status_from_codes(letter, ' ');
        entries.push(match second {
            Some(path) => entry(path, status, Some(first.to_string())),
            None => entry(first, status, None),
        });
    }
    let counts = parse_numstat_z(rest);
    for change in &mut entries {
        let counts = counts.get(&change.path).copied().unwrap_or_default();
        change.added = counts.added;
        change.removed = counts.removed;
    }
    entries
}

#[cfg(test)]
#[path = "branch_changes_tests.rs"]
mod tests;
