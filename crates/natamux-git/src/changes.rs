//! Ports `packages/daemon/src/git/changes.ts`: the files of a worktree that differ from its last
//! commit, with their line counts, and the size of a diff.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use natamux_core::js::utf16_len;
use natamux_proto::workspaces::changes::ChangeStatus;
use natamux_proto::workspaces::workspace::ChangeEntry;
use serde_json::{Value, json};

use crate::diff_stat::read_counts;
use crate::exec::{GitError, git};
use crate::file_diff::{MAX_FILE_BYTES, looks_binary, read_inside_real};

pub use crate::numstat::{LineCounts, NumstatRecord, numstat_records, parse_numstat_z, read_env};

pub fn status_from_codes(index: char, worktree: char) -> ChangeStatus {
    let conflict = index == 'U'
        || worktree == 'U'
        || (index == 'A' && worktree == 'A')
        || (index == 'D' && worktree == 'D');
    if conflict {
        return ChangeStatus::Conflict;
    }
    if index == '?' && worktree == '?' {
        return ChangeStatus::Untracked;
    }
    if index == 'R' || worktree == 'R' {
        return ChangeStatus::Renamed;
    }
    if matches!(index, 'A' | 'C') || matches!(worktree, 'A' | 'C') {
        return ChangeStatus::Added;
    }
    if index == 'D' || worktree == 'D' {
        return ChangeStatus::Deleted;
    }
    ChangeStatus::Modified
}

pub(crate) fn entry(
    path: &str,
    status: ChangeStatus,
    original_path: Option<String>,
) -> ChangeEntry {
    ChangeEntry {
        path: path.to_string(),
        status,
        original_path,
        added: None,
        removed: None,
    }
}

/// Reads the output of `git status --porcelain=v1 -z`. Each entry is "XY path" and a NUL; a renamed
/// or copied file is followed by one more NUL-ended item, its old path.
pub fn parse_status(output: &str) -> Vec<ChangeEntry> {
    let parts: Vec<&str> = output.split('\0').collect();
    let mut entries = Vec::new();
    let mut position = 0;
    while position < parts.len() {
        let item = parts[position];
        position += 1;
        if item.is_empty() || utf16_len(item) < 4 {
            continue;
        }
        let mut codes = item.chars();
        let index = codes.next().unwrap_or(' ');
        let worktree = codes.next().unwrap_or(' ');
        let moved = matches!(index, 'R' | 'C') || matches!(worktree, 'R' | 'C');
        let mut original_path = None;
        if moved {
            original_path = parts.get(position).map(|path| path.to_string());
            position += 1;
        }
        // The first three characters are the two codes and a space.
        let path = item.char_indices().nth(3).map_or("", |(at, _)| &item[at..]);
        entries.push(entry(
            path,
            status_from_codes(index, worktree),
            original_path,
        ));
    }
    entries
}

/// The lines of a text file: one for each line break, and one more for a last line without one.
pub fn count_text_lines(bytes: &[u8]) -> u64 {
    let breaks = bytes.iter().filter(|byte| **byte == b'\n').count() as u64;
    match bytes.last() {
        Some(last) if *last != b'\n' => breaks + 1,
        _ => breaks,
    }
}

// Reading every new file on each refresh would be slow, so only this many are counted.
const MAX_COUNTED_UNTRACKED: usize = 300;
const MAX_CACHED_COUNTS: usize = 5000;
// Node counts all of them at once; a bound keeps the number of threads sane.
const COUNT_THREADS: usize = 8;

struct CachedLines {
    size: u64,
    mtime: Option<SystemTime>,
    lines: Option<u64>,
}

// The line count of an untracked file, by its real path. It is used while the size and the time
// of the last change are the same.
static UNTRACKED_LINES: LazyLock<Mutex<HashMap<PathBuf, CachedLines>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

// A cache that a panicking thread left is still a cache.
fn lock_cache() -> std::sync::MutexGuard<'static, HashMap<PathBuf, CachedLines>> {
    UNTRACKED_LINES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn untracked_counts(worktree: &Path, real_root: &Path, path: &str) -> LineCounts {
    let none = LineCounts::default();
    let Ok(Some(file)) = read_inside_real(worktree, real_root, path) else {
        return none;
    };
    // Git lists a nested repository as one untracked folder.
    if !file.is_file || file.size > MAX_FILE_BYTES {
        return none;
    }
    let hit = lock_cache()
        .get(&file.real)
        .filter(|cached| cached.size == file.size && cached.mtime == file.mtime)
        .map(|cached| cached.lines);
    let lines = match hit {
        Some(lines) => lines,
        None => {
            // An agent can delete the file after the stat. One file must not fail the whole list.
            let Ok(bytes) = file.read() else {
                return none;
            };
            let lines = (!looks_binary(&bytes)).then(|| count_text_lines(&bytes));
            let mut cache = lock_cache();
            if cache.len() >= MAX_CACHED_COUNTS {
                // Other worktrees go first; this one keeps its counts unless it alone is full.
                cache.retain(|real, _| real.starts_with(real_root));
                if cache.len() >= MAX_CACHED_COUNTS {
                    cache.clear();
                }
            }
            let cached = CachedLines {
                size: file.size,
                mtime: file.mtime,
                lines,
            };
            cache.insert(file.real.clone(), cached);
            lines
        }
    };
    match lines {
        Some(lines) => LineCounts {
            added: Some(lines),
            removed: Some(0),
        },
        None => none,
    }
}

// The counts of the untracked files at `paths`, on at most `COUNT_THREADS` threads.
fn count_untracked(worktree: &Path, paths: &[&str]) -> Vec<LineCounts> {
    // A root that cannot be resolved has no readable file.
    let Ok(real_root) = worktree.canonicalize() else {
        return vec![LineCounts::default(); paths.len()];
    };
    let real_root = &real_root;
    let next = &AtomicUsize::new(0);
    let threads = COUNT_THREADS.min(paths.len());
    let mut counted = vec![LineCounts::default(); paths.len()];
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(move || {
                    let mut mine = Vec::new();
                    loop {
                        let at = next.fetch_add(1, AtomicOrdering::Relaxed);
                        let Some(path) = paths.get(at) else {
                            return mine;
                        };
                        mine.push((at, untracked_counts(worktree, real_root, path)));
                    }
                })
            })
            .collect();
        for worker in workers {
            // A worker that panicked leaves its files without counts.
            for (at, counts) in worker.join().unwrap_or_default() {
                counted[at] = counts;
            }
        }
    });
    counted
}

// The counts of the tracked files, by path. It does not read the status output, so it can run
// while `git status` does. The three index-based diffs of `read_diff_stat` walk no tree, where
// one `git diff HEAD` reads every tree object of HEAD.
fn read_tracked_counts(worktree: &Path) -> HashMap<String, LineCounts> {
    // `-M` finds renames even when the user's git config turns them off. A repository without a
    // commit has no HEAD to compare with: no counts then.
    read_counts(worktree, &["-M", "HEAD"]).unwrap_or_default()
}

pub(crate) fn apply_line_counts(
    worktree: &Path,
    entries: Vec<ChangeEntry>,
    tracked: &HashMap<String, LineCounts>,
) -> Vec<ChangeEntry> {
    let untracked: Vec<&str> = entries
        .iter()
        .filter(|entry| entry.status == ChangeStatus::Untracked)
        .map(|entry| entry.path.as_str())
        .take(MAX_COUNTED_UNTRACKED)
        .collect();
    let counted = count_untracked(worktree, &untracked);
    let mut untracked_seen = 0;
    let mut result = Vec::with_capacity(entries.len());
    for mut entry in entries {
        let counts = if entry.status == ChangeStatus::Untracked {
            untracked_seen += 1;
            counted.get(untracked_seen - 1).copied().unwrap_or_default()
        } else {
            tracked.get(&entry.path).copied().unwrap_or_default()
        };
        entry.added = counts.added;
        entry.removed = counts.removed;
        result.push(entry);
    }
    result
}

// `localeCompare` for file paths, close to ICU's root collation: whitespace and punctuation, then
// digits, then letters without regard to case; lower case first on a tie.
fn locale_key(c: char) -> (u32, u32) {
    const PUNCTUATION: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    if let Some(place) = PUNCTUATION.find(c) {
        return (1, place as u32);
    }
    if c.is_whitespace() {
        return (0, c as u32);
    }
    if c.is_ascii_digit() {
        return (2, c as u32);
    }
    (3, c.to_lowercase().next().unwrap_or(c) as u32)
}

/// Node's `a.localeCompare(b)`, for names of files and branches. Not the whole of ICU: accents
/// and other scripts compare by code point.
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    let primary = a.chars().map(locale_key).cmp(b.chars().map(locale_key));
    primary.then_with(|| {
        a.chars()
            .zip(b.chars())
            .map(|(x, y)| x.is_uppercase().cmp(&y.is_uppercase()))
            .find(|order| order.is_ne())
            .unwrap_or(Ordering::Equal)
    })
}

/// The sort key of `locale_compare`, built once a path. Equal keys of the first part mean names
/// of the same length, so the case flags then compare as `locale_compare`'s tie does.
pub fn locale_sort_key(text: &str) -> (Vec<(u32, u32)>, Vec<bool>) {
    let primary = text.chars().map(locale_key).collect();
    (primary, text.chars().map(char::is_uppercase).collect())
}

/// What `parse_status` reads.
pub(crate) fn read_status(worktree: &Path) -> Result<String, GitError> {
    let args = ["status", "--porcelain=v1", "-z", "--untracked-files=all"];
    git(worktree, &args, None, &read_env())
}

/// The files of a worktree that differ from its last commit, including files not tracked yet,
/// sorted by path. With `counts`, each file also has the lines it adds and removes (None when not
/// known). Without, it costs one git call and the counts are None: Node leaves the keys out, which
/// `change_json` does with `with_counts` false.
pub fn list_changes(worktree: &Path, counts: bool) -> Result<Vec<ChangeEntry>, GitError> {
    let (output, tracked) = if counts {
        // The numstat does not need the status output, so the two git calls overlap.
        std::thread::scope(|scope| {
            let numstat = scope.spawn(|| read_tracked_counts(worktree));
            let output = read_status(worktree);
            // A numstat thread that panicked leaves the tracked files without counts.
            (output, Some(numstat.join().unwrap_or_default()))
        })
    } else {
        (read_status(worktree), None)
    };
    let mut entries = parse_status(&output?);
    entries.sort_by_cached_key(|entry| locale_sort_key(&entry.path));
    Ok(match tracked {
        Some(tracked) => apply_line_counts(worktree, entries, &tracked),
        None => entries,
    })
}

/// A change as Node sends it: `path`, `status`, `originalPath`, and with `with_counts` also
/// `added` and `removed` (null when not known).
pub fn change_json(entry: &ChangeEntry, with_counts: bool) -> Value {
    let mut value = json!({
        "path": entry.path,
        "status": entry.status.letter(),
        "originalPath": entry.original_path,
    });
    if with_counts && let Some(map) = value.as_object_mut() {
        map.insert("added".to_string(), json!(entry.added));
        map.insert("removed".to_string(), json!(entry.removed));
    }
    value
}

#[cfg(test)]
#[path = "changes_tests.rs"]
mod tests;
