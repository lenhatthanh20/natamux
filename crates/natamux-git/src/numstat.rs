//! The line counts that `git diff --numstat -z` prints, and the git settings of the reads that
//! the dashboard polls.

use std::collections::HashMap;

use crate::exec::with_git_config;

/// Added and removed lines of one file. None for a file that is binary or not known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LineCounts {
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

/// One record of `git diff --numstat -z`. `old_path` is set for a rename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumstatRecord {
    pub path: String,
    pub old_path: Option<String>,
    pub counts: LineCounts,
}

/// Reads `git diff --numstat -z`. A record is "added<TAB>removed<TAB>path" and a NUL. For a
/// rename the path is empty and two NUL-ended items follow, the old path and the new one. Binary
/// files have "-" for both counts.
pub fn numstat_records(output: &str) -> Vec<NumstatRecord> {
    let parts: Vec<&str> = output.split('\0').collect();
    let mut records = Vec::new();
    let mut position = 0;
    while position < parts.len() {
        let item = parts[position];
        position += 1;
        let Some((added, rest)) = item.split_once('\t') else {
            continue;
        };
        let Some((removed, path)) = rest.split_once('\t') else {
            continue;
        };
        let mut path = path;
        let mut old_path = None;
        if path.is_empty() {
            // The old path is at `position`, the new one after it.
            old_path = parts.get(position).copied();
            path = parts.get(position + 1).copied().unwrap_or("");
            position += 2;
        }
        if path.is_empty() {
            continue;
        }
        let number = |text: &str| if text == "-" { None } else { text.parse().ok() };
        records.push(NumstatRecord {
            path: path.to_string(),
            old_path: old_path.map(str::to_string),
            counts: LineCounts {
                added: number(added),
                removed: number(removed),
            },
        });
    }
    records
}

/// `numstat_records` keyed by the path the file has now.
pub fn parse_numstat_z(output: &str) -> HashMap<String, LineCounts> {
    numstat_records(output)
        .into_iter()
        .map(|record| (record.path, record.counts))
        .collect()
}

/// The settings of the status and diff reads the dashboard polls. If they took index.lock, an
/// agent's git add or commit in the same worktree would fail. `git diff` writes the index even
/// with optional locks off, so `diff.autoRefreshIndex` is off too.
pub fn read_env() -> Vec<(String, String)> {
    let count = std::env::var("GIT_CONFIG_COUNT").ok();
    let mut env = with_git_config(count.as_deref(), &[("diff.autoRefreshIndex", "false")]);
    env.push(("GIT_OPTIONAL_LOCKS".to_string(), "0".to_string()));
    env
}
