//! Replace in files (T-0432). Each file is read again and must still be the one the search
//! read (its version); only the matches whose start the app sent are replaced. The text is
//! edited in place, so its line ends stay, and it is written with the save of the editor.

use std::collections::HashSet;
use std::path::Path;

use natamux_core::workspaces::text_find::replacements;
use natamux_proto::workspaces::search::{
    ReplaceAnswer, ReplaceFile, ReplaceRequest, ReplacedFile, Skipped,
};

use crate::workspaces::errors::WorkspaceError;
use crate::workspaces::files::write_workspace_file;
use crate::workspaces::search::{options_of, read_text};

/// One entry per file asked for, in that order. One file that fails never stops the others.
pub fn replace(root: &Path, request: &ReplaceRequest) -> ReplaceAnswer {
    ReplaceAnswer {
        files: request
            .files
            .iter()
            .map(|file| replace_one(root, request, file))
            .collect(),
    }
}

fn replace_one(root: &Path, request: &ReplaceRequest, file: &ReplaceFile) -> ReplacedFile {
    let skipped = |why| ReplacedFile {
        path: file.path.clone(),
        replaced: 0,
        version: None,
        skipped: Some(why),
    };
    let Some((text, version)) = read_text(root, &file.path) else {
        return skipped(Skipped::Unreadable);
    };
    if version != file.version {
        return skipped(Skipped::Changed);
    }
    let options = options_of(&request.query);
    let keep_case = request.preserve_case && !options.regex;
    let (term, with) = (&request.query.term, &request.with);
    let Ok(all) = replacements(&text, term, options, with, keep_case) else {
        return skipped(Skipped::Unreadable);
    };
    let wanted: Option<HashSet<u64>> = file.starts.clone().map(|s| s.into_iter().collect());
    let picked: Vec<_> = all
        .into_iter()
        .filter(|(range, _)| is_wanted(wanted.as_ref(), range.start))
        .collect();
    if picked.is_empty() {
        return ReplacedFile {
            path: file.path.clone(),
            replaced: 0,
            version: Some(version),
            skipped: None,
        };
    }
    let mut out = text;
    // Back to front, so the ranges still to come stay where they were.
    for (range, new) in picked.iter().rev() {
        out.replace_range(range.clone(), new);
    }
    match write_workspace_file(root, &file.path, &out, &version) {
        Ok(saved) => ReplacedFile {
            path: file.path.clone(),
            replaced: picked.len() as u32,
            version: Some(saved.version),
            skipped: None,
        },
        Err(WorkspaceError::TooLarge(_)) => skipped(Skipped::TooLarge),
        Err(WorkspaceError::ChangedOnDisk(_)) => skipped(Skipped::Changed),
        Err(_) => skipped(Skipped::WriteFailed),
    }
}

/// None: every match of the file.
fn is_wanted(wanted: Option<&HashSet<u64>>, start: usize) -> bool {
    wanted.is_none_or(|set| set.contains(&(start as u64)))
}

#[cfg(test)]
#[path = "replace_tests.rs"]
mod tests;
