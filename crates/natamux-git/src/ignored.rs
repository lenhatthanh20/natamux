//! The files git ignores in a worktree, such as an edited `.env` or a local database. A removal
//! deletes them with the folder, and `git status` alone never shows them.

use std::fs;
use std::path::Path;
use std::time::Duration;

use natamux_proto::workspaces::workspace::IgnoredFiles;

use crate::exec::{GitError, git};
use crate::numstat::read_env;

/// A person reads the answer in an open dialog, so a slow read is given up.
const READ_LIMIT: Duration = Duration::from_secs(5);
/// The dialogs name this many.
const SHOWN_NAMES: usize = 5;

/// Folders that an install, a build or a test run makes again.
const BUILD_FOLDERS: &[&str] = &[
    ".build",
    ".cache",
    ".dart_tool",
    ".gradle",
    ".mypy_cache",
    ".next",
    ".nuxt",
    ".parcel-cache",
    ".pnpm-store",
    ".pytest_cache",
    ".ruff_cache",
    ".svelte-kit",
    ".tox",
    ".turbo",
    ".venv",
    "DerivedData",
    "Pods",
    "__pycache__",
    "bin",
    "bower_components",
    "build",
    "coverage",
    "dist",
    "node_modules",
    "obj",
    "out",
    "target",
    "vendor",
    "venv",
];
/// Files the file manager makes.
const SYSTEM_FILES: &[&str] = &[".DS_Store", "Thumbs.db"];

/// What git ignores in `worktree`, without build folders, links (their target stays) and the
/// `own` paths of Natamux. A folder that is ignored as a whole is one entry with a "/" at its
/// end. A read over `READ_LIMIT` is an error.
pub fn ignored_files(worktree: &Path, own: &[&str]) -> Result<IgnoredFiles, GitError> {
    // `matching` names the path that a pattern matches: git does not look into `node_modules/`,
    // and a folder that only holds ignored files does not hide their names.
    let args = [
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=normal",
        "--ignored=matching",
        "--ignore-submodules=all",
        "--no-renames",
    ];
    let output = git(worktree, &args, Some(READ_LIMIT), &read_env())?;
    let mut found = IgnoredFiles::default();
    for item in output.split('\0') {
        if let Some(path) = item.strip_prefix("!! ") {
            add(worktree, path, own, &mut found);
        }
    }
    Ok(found)
}

fn add(worktree: &Path, path: &str, own: &[&str], found: &mut IgnoredFiles) {
    // A folder has no name here: its path ends with "/".
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    let made_again = folders
        .split('/')
        .any(|folder| BUILD_FOLDERS.contains(&folder));
    if made_again || SYSTEM_FILES.contains(&name) || own.contains(&path.trim_end_matches('/')) {
        return;
    }
    let on_disk = worktree.join(path);
    if name.is_empty() {
        let names = children(&on_disk);
        // A repository that ignores all of `.claude/`: only what is not Natamux's counts.
        if own.iter().any(|each| each.starts_with(path)) {
            for child in names {
                add(worktree, &format!("{path}{child}"), own, found);
            }
            return;
        }
        if names.is_empty() {
            return;
        }
    } else if on_disk.is_symlink() {
        return;
    }
    found.total += 1;
    if found.names.len() < SHOWN_NAMES {
        found.names.push(path.to_string());
    }
}

/// The names in `folder`, sorted. A folder ends with "/", as git prints it.
fn children(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| {
            let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
            let end = if is_dir { "/" } else { "" };
            format!("{}{end}", entry.file_name().to_string_lossy())
        })
        .collect();
    names.sort();
    names
}

#[cfg(test)]
#[path = "ignored_tests.rs"]
mod tests;
