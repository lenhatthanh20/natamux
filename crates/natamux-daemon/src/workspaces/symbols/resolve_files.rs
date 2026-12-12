//! The source line of a definition, for the Mod+hover hint of the editor (T-0443).

use std::collections::HashMap;
use std::path::Path;

use natamux_git::file_diff::MAX_FILE_BYTES;
use natamux_proto::workspaces::symbols::SymbolList;
use natamux_syntax::definitions::signature_line;

use crate::workspaces::files::{resolve_inside, text_of};

/// The text of a file, with the guards of every explorer request. None: it is skipped.
fn read(root: &Path, path: &str) -> Option<String> {
    let file = resolve_inside(root, path).ok()?;
    if !file.is_file || file.size > MAX_FILE_BYTES {
        return None;
    }
    text_of(file.read().ok()?)
}

/// Fills `line` of every hit. A file is read once; a hit of a file that cannot be read has none.
pub fn with_lines(root: &Path, list: &mut SymbolList) {
    let mut texts: HashMap<String, Option<String>> = HashMap::new();
    for hit in &mut list.hits {
        if hit.kind == "file" {
            continue;
        }
        let text = texts
            .entry(hit.path.clone())
            .or_insert_with(|| read(root, &hit.path));
        let line = text.as_deref().map(|text| signature_line(text, hit.row));
        hit.line = line.filter(|line| !line.is_empty());
    }
}

#[cfg(test)]
#[path = "resolve_files_tests.rs"]
mod tests;
