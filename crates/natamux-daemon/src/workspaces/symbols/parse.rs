//! Which files the index reads, their language, and the parse of one file (T-0434).

use std::collections::HashMap;
use std::path::Path;

use natamux_git::file_diff::looks_binary;
use natamux_syntax::definitions::{Definition, index_text, is_indexed};
use natamux_syntax::languages::{LANGS, Lang, lang_for};
use natamux_syntax::php_facts::PhpFacts;

pub const MAX_BYTES: u64 = 1024 * 1024;
/// The first bytes of a file that are read for a minified look.
const LOOK_BYTES: usize = 64 * 1024;
const MAX_LINE: usize = 5_000;

/// The custom extensions the app sends: `ext:Language` pairs joined by `,`.
#[derive(Default)]
pub struct Types(HashMap<String, &'static Lang>);

impl Types {
    pub fn parse(text: &str) -> Types {
        let mut map = HashMap::new();
        for pair in text.split(',') {
            let Some((ext, name)) = pair.split_once(':') else {
                continue;
            };
            let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
            let lang = LANGS
                .iter()
                .find(|lang| lang.name.eq_ignore_ascii_case(name.trim()));
            if let (false, Some(lang)) = (ext.is_empty(), lang) {
                map.insert(ext, lang);
            }
        }
        Types(map)
    }
}

/// The indexed language of a path: the custom map first, then the table of the editor.
pub fn lang_of(path: &str, types: &Types) -> Option<&'static Lang> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let custom = name
        .rsplit_once('.')
        .and_then(|(_, ext)| types.0.get(&ext.to_ascii_lowercase()));
    let lang = custom.copied().or_else(|| lang_for(path))?;
    (is_indexed(lang) && !is_generated_name(name)).then_some(lang)
}

fn is_generated_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.contains(".min.") || name.contains(".bundle.")
}

/// A long line in the first 64 KB: minified or generated, so it is all noise.
fn looks_generated(text: &str) -> bool {
    let head = &text.as_bytes()[..text.len().min(LOOK_BYTES)];
    head.split(|byte| *byte == b'\n')
        .any(|line| line.len() > MAX_LINE)
}

/// The definitions and PHP facts of one file.
pub struct Parsed {
    pub defs: Vec<Definition>,
    pub facts: Option<PhpFacts>,
}

/// None: the file is gone or cannot be read. A file that is too large, binary, not UTF-8 or
/// generated gives no definitions, so it is not read again while its blob stays the same.
pub fn parse_file(path: &Path, lang: &'static Lang) -> Option<Parsed> {
    let empty = || Parsed {
        defs: Vec::new(),
        facts: None,
    };
    // A link could lead out of the worktree: it is not read.
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Some(empty());
    }
    let bytes = std::fs::read(path).ok()?;
    if looks_binary(&bytes) {
        return Some(empty());
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return Some(empty());
    };
    if looks_generated(&text) {
        return Some(empty());
    }
    Some(match index_text(lang, &text) {
        Some((defs, facts)) => Parsed { defs, facts },
        None => empty(),
    })
}

#[cfg(test)]
#[path = "parse_tests.rs"]
mod tests;
