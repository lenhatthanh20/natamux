//! The size of a worktree's diff, for the dashboard: files, added and removed lines.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use natamux_proto::workspaces::workspace::DiffStat;

use crate::exec::{GitError, checked_ref, git};
use crate::numstat::{LineCounts, NumstatRecord, numstat_records, parse_numstat_z, read_env};

// Windows caps a command line at 32k characters, so the paths in both go in chunks.
pub(crate) const MAX_PATHSPEC_BYTES: usize = 16 * 1024;

/// The worktree against the commit where its branch left `base`, or against HEAD without a base.
///
/// One diff of a commit against the worktree reads every tree object of the commit: 13 s on a
/// 43k-file repository when its packs are not in the OS cache. Two diffs need no tree walk:
/// commit against index (the cache-tree skips unchanged folders, 0.02 s) and index against
/// worktree (one stat per file, 1.3 s). A file in both gets its counts from a third diff limited
/// to those files.
pub fn read_diff_stat(worktree: &Path, base: Option<&str>) -> Result<DiffStat, GitError> {
    read_diff_stat_in_chunks(worktree, base, MAX_PATHSPEC_BYTES)
}

fn read_diff_stat_in_chunks(
    worktree: &Path,
    base: Option<&str>,
    max_bytes: usize,
) -> Result<DiffStat, GitError> {
    // Node runs `merge-base HEAD <base>`, then diffs against that; `--merge-base` is the same in
    // one git process.
    let base = base.map(checked_ref).transpose()?;
    let from: Vec<&str> = match base {
        None => vec!["HEAD"],
        Some(base) => vec!["--merge-base", base],
    };
    let counts = read_counts_in_chunks(worktree, &from, max_bytes)?;
    Ok(sum_counts(counts.values()))
}

/// The counts per file of the worktree against `from` (diff arguments such as `["HEAD"]`), keyed
/// by the path the file has now, with the three diffs of `read_diff_stat`: no tree walk.
pub(crate) fn read_counts(
    worktree: &Path,
    from: &[&str],
) -> Result<HashMap<String, LineCounts>, GitError> {
    read_counts_in_chunks(worktree, from, MAX_PATHSPEC_BYTES)
}

fn read_counts_in_chunks(
    worktree: &Path,
    from: &[&str],
    max_bytes: usize,
) -> Result<HashMap<String, LineCounts>, GitError> {
    let mut cached = vec!["--cached"];
    cached.extend_from_slice(from);
    let staged = numstat_records(&numstat(worktree, &cached, &[])?);
    let changed = parse_numstat_z(&numstat(worktree, &[], &[])?);
    let chunks = paths_in_both(&staged, &changed, max_bytes);
    let mut exact = HashMap::new();
    for chunk in &chunks {
        exact.extend(parse_numstat_z(&numstat(worktree, from, chunk)?));
    }
    Ok(merge_counts(&staged, &changed, &chunks.concat(), &exact))
}

// `git diff --numstat -z <args> -- <paths>`, without writing the index.
pub(crate) fn numstat(
    worktree: &Path,
    args: &[&str],
    paths: &[String],
) -> Result<String, GitError> {
    let mut all = vec!["diff", "--numstat", "-z"];
    all.extend_from_slice(args);
    all.push("--");
    all.extend(paths.iter().map(String::as_str));
    let mut env = read_env();
    // A name with `*`, `?` or `[` matches only itself.
    env.push(("GIT_LITERAL_PATHSPECS".to_string(), "1".to_string()));
    git(worktree, &all, None, &env)
}

/// The staged paths that the worktree changes again, in chunks of at most `max_bytes` (a longer
/// path gets its own chunk). The old path of a rename stays in the chunk of its new path, so a
/// diff limited to the chunk still sees the rename.
pub(crate) fn paths_in_both(
    staged: &[NumstatRecord],
    changed: &HashMap<String, LineCounts>,
    max_bytes: usize,
) -> Vec<Vec<String>> {
    let mut chunks: Vec<Vec<String>> = Vec::new();
    let mut size = 0;
    for record in staged {
        if !changed.contains_key(&record.path) {
            continue;
        }
        let pair: Vec<String> = std::iter::once(record.path.clone())
            .chain(record.old_path.clone())
            .collect();
        let pair_size: usize = pair.iter().map(String::len).sum();
        match chunks.last_mut() {
            Some(chunk) if size + pair_size <= max_bytes => {
                chunk.extend(pair);
                size += pair_size;
            }
            _ => {
                chunks.push(pair);
                size = pair_size;
            }
        }
    }
    chunks
}

/// Each path counted once: from `exact` for the paths in `both`, else from the staged or the
/// worktree list. A path in `both` that `exact` leaves out has no change in the end.
pub(crate) fn merge_counts(
    staged: &[NumstatRecord],
    changed: &HashMap<String, LineCounts>,
    both: &[String],
    exact: &HashMap<String, LineCounts>,
) -> HashMap<String, LineCounts> {
    let both: HashSet<&str> = both.iter().map(String::as_str).collect();
    let mut all: HashMap<String, LineCounts> = HashMap::new();
    for record in staged {
        all.insert(record.path.clone(), record.counts);
    }
    for (path, counts) in changed {
        all.insert(path.clone(), *counts);
    }
    all.retain(|path, _| !both.contains(path.as_str()));
    for (path, counts) in exact {
        all.insert(path.clone(), *counts);
    }
    all
}

#[cfg(test)]
pub(crate) fn merge_stat(
    staged: &[NumstatRecord],
    changed: &HashMap<String, LineCounts>,
    both: &[String],
    exact: &HashMap<String, LineCounts>,
) -> DiffStat {
    sum_counts(merge_counts(staged, changed, both, exact).values())
}

// Binary files count as files, without lines.
fn sum_counts<'a>(counts: impl IntoIterator<Item = &'a LineCounts>) -> DiffStat {
    let mut stat = DiffStat::default();
    for counts in counts {
        stat.files += 1;
        stat.added += counts.added.unwrap_or(0);
        stat.removed += counts.removed.unwrap_or(0);
    }
    stat
}

#[cfg(test)]
#[path = "diff_stat_tests.rs"]
mod tests;
