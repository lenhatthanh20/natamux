//! The work of a whole branch: the files of a worktree that differ from the commit where its
//! branch left its base, committed or not, with the files git does not track yet.

use std::collections::{HashMap, HashSet};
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

/// A record of `git diff --raw --numstat`.
pub(crate) struct RawChange {
    entry: ChangeEntry,
    /// The old blob of a binary file that is in the diff for its time stamp: git did not say if
    /// the content differs too.
    unsure: Option<String>,
}

/// The files of a worktree that differ from the commit `from`, sorted by path, with the lines of
/// each. Untracked files are in it: git's own diff against a commit leaves them out.
pub fn list_branch_changes(worktree: &Path, from: &str) -> Result<Vec<ChangeEntry>, GitError> {
    // The status does not need the diffs, so the git calls overlap.
    let (status, diffs) = std::thread::scope(|scope| {
        let diffs = scope.spawn(|| -> Result<_, GitError> {
            let staged = raw_diff(worktree, &["--cached", from], &[])?;
            Ok((staged, raw_diff(worktree, &[], &[])?))
        });
        (read_status(worktree), diffs.join())
    });
    let diffs = diffs.unwrap_or_else(|_| Err(GitError("git diff failed".into())));
    let (staged, mut changed) = diffs?;
    let status = parse_status(&status?);
    // With `diff.autoRefreshIndex` off, a file with only a new time stamp is in the diff too. The
    // status compares the content.
    let reported: HashSet<&str> = status
        .iter()
        .flat_map(|change| [Some(&change.path), change.original_path.as_ref()])
        .flatten()
        .map(String::as_str)
        .collect();
    changed.retain(|change| reported.contains(change.entry.path.as_str()));
    let mut all = merge_diffs(worktree, from, staged, changed)?;
    for change in status {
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

/// The tracked files that differ from `from`, by path: `staged` (`from` against the index),
/// `changed` (the index against the worktree), and a third diff for the files in both. No diff
/// walks a tree, as `read_diff_stat` says.
fn merge_diffs(
    worktree: &Path,
    from: &str,
    staged: Vec<RawChange>,
    changed: Vec<RawChange>,
) -> Result<HashMap<String, ChangeEntry>, GitError> {
    let records: Vec<NumstatRecord> = staged
        .iter()
        .map(|change| NumstatRecord {
            path: change.entry.path.clone(),
            old_path: change.entry.original_path.clone(),
            counts: LineCounts::default(),
        })
        .collect();
    let changed_paths: HashMap<String, LineCounts> = changed
        .iter()
        .map(|change| (change.entry.path.clone(), LineCounts::default()))
        .collect();
    let in_both = paths_in_both(&records, &changed_paths, MAX_PATHSPEC_BYTES);
    let by_path = |change: RawChange| (change.entry.path.clone(), change);
    let mut all: HashMap<String, RawChange> =
        staged.into_iter().chain(changed).map(by_path).collect();
    for path in in_both.iter().flatten() {
        all.remove(path);
    }
    for chunk in &in_both {
        let exact = raw_diff(worktree, &[from], chunk)?;
        all.extend(exact.into_iter().map(by_path));
    }
    drop_same_content(worktree, &mut all);
    let entries = all.into_iter().map(|(path, change)| (path, change.entry));
    Ok(entries.collect())
}

// Windows caps a command line at 32k characters.
const HASHED_AT_ONCE: usize = 50;

/// Leaves out the binary files that hold the bytes of their old blob, such as one put back as it
/// was in the base.
fn drop_same_content(worktree: &Path, all: &mut HashMap<String, RawChange>) {
    let unsure: Vec<(String, String)> = all
        .iter()
        .filter_map(|(path, change)| Some((path.clone(), change.unsure.clone()?)))
        .collect();
    for chunk in unsure.chunks(HASHED_AT_ONCE) {
        let mut args = vec!["hash-object", "--"];
        args.extend(chunk.iter().map(|(path, _)| path.as_str()));
        // A file that went away since the diff fails the call: its chunk then stays in the list.
        let Ok(hashes) = git(worktree, &args, None, &[]) else {
            continue;
        };
        for ((path, blob), hash) in chunk.iter().zip(hashes.lines()) {
            if hash == blob {
                all.remove(path);
            }
        }
    }
}

fn raw_diff(worktree: &Path, args: &[&str], paths: &[String]) -> Result<Vec<RawChange>, GitError> {
    // `-M` finds renames even when the user's git config turns them off.
    let mut all = vec!["--raw", "--no-abbrev", "-M"];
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
/// the path, or the old and the new path of a rename), then the numstat records. A text file that
/// is in the diff only for its time stamp is left out.
pub(crate) fn parse_raw_numstat(output: &str) -> Vec<RawChange> {
    let mut rest = output;
    let mut changes = Vec::new();
    while rest.starts_with(':') {
        let (Some(head), Some(first)) = (next_item(&mut rest), next_item(&mut rest)) else {
            break;
        };
        let fields: Vec<&str> = head.trim_start_matches(':').split(' ').collect();
        let [old_mode, new_mode, old_blob, new_blob, code] = fields[..] else {
            break;
        };
        // The status can have a score after its letter, as in `R100`.
        let letter = code.chars().next().unwrap_or('M');
        let second = if matches!(letter, 'R' | 'C') {
            next_item(&mut rest)
        } else {
            None
        };
        let status = status_from_codes(letter, ' ');
        // Zeros stand for a file of the worktree that git did not hash.
        let not_hashed = new_blob.bytes().all(|byte| byte == b'0');
        let unsure = letter == 'M' && old_mode == new_mode && not_hashed;
        changes.push(RawChange {
            entry: match second {
                Some(path) => entry(path, status, Some(first.to_string())),
                None => entry(first, status, None),
            },
            unsure: unsure.then(|| old_blob.to_string()),
        });
    }
    let counts = parse_numstat_z(rest);
    changes.retain_mut(|change| match counts.get(&change.entry.path) {
        Some(found) => {
            change.entry.added = found.added;
            change.entry.removed = found.removed;
            if found.added.is_some() {
                change.unsure = None;
            }
            true
        }
        // The numstat compares the content of text files, and has every other change.
        None => change.unsure.is_none(),
    });
    changes
}

#[cfg(test)]
#[path = "branch_changes_tests.rs"]
mod tests;
