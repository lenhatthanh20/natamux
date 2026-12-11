//! Reads of refs from the files git keeps them in, so a plain question needs no git process.
//! Every answer that is not certain is None or false, and the caller then asks git.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::exec::git_dirs;

// The shared git folder of a checkout, when refs are plain files (not the reftable format).
fn plain_common_dir(repo: &Path) -> Option<PathBuf> {
    let (_, common) = git_dirs(repo)?;
    (!common.join("reftable").exists()).then_some(common)
}

// The names in packed-refs. None: the file is there but unreadable.
fn packed_names(common: &Path) -> Option<Vec<String>> {
    match std::fs::read_to_string(common.join("packed-refs")) {
        Ok(text) => Some(
            text.lines()
                .filter(|line| !line.starts_with(['#', '^']))
                .filter_map(|line| line.split_once(' '))
                .map(|(_, name)| name.to_string())
                .collect(),
        ),
        Err(error) if error.kind() == ErrorKind::NotFound => Some(Vec::new()),
        Err(_) => None,
    }
}

/// The branch `refs/remotes/origin/HEAD` points at (`Some(Some(name))`), or `Some(None)` when it
/// is not set. None when this cannot tell, as with an odd form: ask git then.
pub fn origin_head_branch(repo: &Path) -> Option<Option<String>> {
    let common = plain_common_dir(repo)?;
    let text = match std::fs::read_to_string(common.join("refs/remotes/origin/HEAD")) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Some(None),
        Err(_) => return None,
    };
    let name = text.trim_end().strip_prefix("ref: refs/remotes/origin/")?;
    (!name.is_empty()).then(|| Some(name.to_string()))
}

/// True only when it is certain that no ref is called `name`.
pub fn ref_is_absent(repo: &Path, name: &str) -> bool {
    let Some(common) = plain_common_dir(repo) else {
        return false;
    };
    !common.join(name).exists()
        && packed_names(&common).is_some_and(|names| names.iter().all(|known| known != name))
}

/// True only when it is certain that no ref is under `prefix` (given with its end "/").
pub fn no_refs_under(repo: &Path, prefix: &str) -> bool {
    let Some(common) = plain_common_dir(repo) else {
        return false;
    };
    !common.join(prefix.trim_end_matches('/')).exists()
        && packed_names(&common)
            .is_some_and(|names| names.iter().all(|name| !name.starts_with(prefix)))
}

#[cfg(test)]
#[path = "ref_files_tests.rs"]
mod tests;
