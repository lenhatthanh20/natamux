//! The usages of a name (T-0443): the files Find in Files reads, the ones that hold the name as a
//! whole word, parsed on the parse pool; the syntax of each match decides (natamux-syntax) and,
//! for PHP with a known class, the receiver filter. No reference index is stored.

use std::ops::Range;
use std::path::Path;
use std::time::{Duration, Instant};

use natamux_git::file_diff::MAX_FILE_BYTES;
use natamux_git::tracked::list_files;
use natamux_proto::workspaces::symbols::{DefinitionQuery, Usage, UsageList, UsageQuery};
use natamux_syntax::definitions::{Kind, parse_text};
use natamux_syntax::languages::Lang;
use natamux_syntax::lookup::{Lookup, lookup_at};
use natamux_syntax::usages::{Target, usages_in};

use crate::workspaces::changes::MAX_FILE_NAMES;
use crate::workspaces::errors::WorkspaceResult;
use crate::workspaces::files::{resolve_inside_real, text_of};
use crate::workspaces::search::{SEARCH_TIME, line_matches};
use crate::workspaces::symbols::parse::{Types, lang_of};
use crate::workspaces::symbols::queue::{pool, pool_size};
use crate::workspaces::symbols::resolve::definitions;
use crate::workspaces::symbols::worktree::Snapshot;

/// A page ends after the first file that brings the count to this many.
pub const PAGE: usize = 100;
pub const USAGE_TIME: Duration = SEARCH_TIME;

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `text` holds `name` as a whole word.
fn has_word(text: &str, name: &str, ignore_case: bool) -> bool {
    if ignore_case {
        let (text, name) = (text.to_ascii_lowercase(), name.to_ascii_lowercase());
        return has_word(&text, &name, false);
    }
    text.match_indices(name).any(|(at, found)| {
        let head = text.get(..at).unwrap_or("");
        let rest = text.get(at + found.len()..).unwrap_or("");
        let (before, after) = (head.chars().next_back(), rest.chars().next());
        !before.is_some_and(is_word) && !after.is_some_and(is_word)
    })
}

/// The question of Go to Definition for the name at a match.
fn definition_query(lookup: &Lookup, from: &str, types: &str) -> DefinitionQuery {
    let call = lookup.call.as_ref();
    let prop = lookup.prop.as_ref();
    DefinitionQuery {
        name: lookup.name.clone(),
        want: lookup.want.as_str().to_owned(),
        class: lookup.class.clone(),
        self_class: lookup.self_class.clone(),
        call_class: call.and_then(|(class, _)| class.clone()),
        call_name: call.map(|(_, name)| name.clone()),
        from: from.to_owned(),
        types: types.to_owned(),
        prop_class: prop.map(|(class, _)| class.clone()),
        prop_name: prop.map(|(_, name)| name.clone()),
        with_line: false,
    }
}

/// The row of a match: its place and its line without leading white space.
fn usage_row(path: &str, text: &str, range: &Range<usize>, row: u32) -> Option<Usage> {
    let head = text.get(..range.start)?;
    let line_start = head.rfind('\n').map_or(0, |at| at + 1);
    let tail = text.get(range.start..)?;
    let line_end = tail.find('\n').map_or(text.len(), |at| range.start + at);
    let full = text.get(line_start..line_end)?;
    let full = full.strip_suffix('\r').unwrap_or(full);
    let end = range.end.min(line_start + full.len());
    if end <= range.start {
        return None;
    }
    let local = range.start - line_start..end - line_start;
    let column = full.get(..local.start)?.chars().count() as u32;
    let rows = line_matches(full, std::slice::from_ref(&local), 1).0;
    let found = rows.first()?;
    let shown = found.line_text.trim_start();
    let cut = (found.line_text.chars().count() - shown.chars().count()) as u32;
    let (from, to) = found.ranges.first().copied()?;
    Some(Usage {
        path: path.to_owned(),
        row,
        column,
        line_text: shown.to_owned(),
        range: (from.saturating_sub(cut), to.saturating_sub(cut)),
    })
}

/// What every file of one request shares.
struct Job<'a> {
    root: &'a Path,
    real_root: &'a Path,
    snap: &'a Snapshot,
    query: &'a UsageQuery,
    types: &'a Types,
    kind: Kind,
}

impl Job<'_> {
    fn read(&self, path: &str) -> Option<String> {
        let file = resolve_inside_real(self.root, self.real_root, path).ok()?;
        if !file.is_file || file.size > MAX_FILE_BYTES {
            return None;
        }
        text_of(file.read().ok()?)
    }

    /// PHP does not tell `Foo` from `foo` for classes and functions.
    fn ignores_case(&self, lang: &Lang) -> bool {
        lang.name == "PHP" && matches!(self.kind, Kind::Class | Kind::Function)
    }

    /// The usages of one file, in place order. Empty for a file that is skipped.
    fn file(&self, path: &str, lang: &'static Lang) -> Vec<Usage> {
        let Some(text) = self.read(path) else {
            return Vec::new();
        };
        if !has_word(&text, &self.query.name, self.ignores_case(lang)) {
            return Vec::new();
        }
        let Some(tree) = parse_text(lang, &text) else {
            return Vec::new();
        };
        let target = Target {
            name: &self.query.name,
            kind: self.kind,
        };
        let ranges = usages_in(lang, &tree, &text, &target);
        // The receiver filter is for PHP with a known class only.
        let filter = lang.name == "PHP" && self.query.class.is_some();
        let leads = |range: &Range<usize>| {
            if !filter {
                return false;
            }
            let looked = lookup_at(lang, &tree, &text, range.start, range.clone());
            self.leads_elsewhere(path, &looked)
        };
        self.rows(path, &text, ranges, &leads)
    }

    fn rows(
        &self,
        path: &str,
        text: &str,
        ranges: Vec<Range<usize>>,
        leads: &dyn Fn(&Range<usize>) -> bool,
    ) -> Vec<Usage> {
        let mut out = Vec::new();
        let (mut row, mut counted) = (0u32, 0usize);
        for range in ranges {
            let before = text.get(counted..range.start).unwrap_or("");
            row += before.bytes().filter(|byte| *byte == b'\n').count() as u32;
            counted = range.start;
            let Some(usage) = usage_row(path, text, &range, row) else {
                continue;
            };
            if !self.is_declaration(path, &usage) && !leads(&range) {
                out.push(usage);
            }
        }
        out
    }

    fn is_declaration(&self, path: &str, usage: &Usage) -> bool {
        let query = self.query;
        path == query.path && (usage.row, usage.column) == (query.row, query.column)
    }

    /// The match leads to one definition that is not the declaration: it is another symbol of
    /// the same name (a receiver of another class).
    fn leads_elsewhere(&self, path: &str, looked: &Lookup) -> bool {
        let ask = definition_query(looked, path, &self.query.types);
        let found = definitions(self.snap, &ask, self.types);
        let query = self.query;
        let [hit] = found.hits.as_slice() else {
            return false;
        };
        let place = (hit.path.as_str(), hit.row, hit.column);
        hit.exact && place != (query.path.as_str(), query.row, query.column)
    }
}

/// One page of the usages of `query.name`. `time` is the time limit and `stop` is asked between
/// two batches of files: true ends the search (a newer request of the task runs).
pub fn usages(
    root: &Path,
    snap: &Snapshot,
    query: &UsageQuery,
    time: Duration,
    stop: &dyn Fn() -> bool,
) -> WorkspaceResult<UsageList> {
    let (paths, _) = list_files(root, MAX_FILE_NAMES)?;
    let types = Types::parse(&query.types);
    let mut files: Vec<(String, &'static Lang)> = Vec::new();
    for path in paths {
        if path.as_str() <= query.after.as_str() {
            continue;
        }
        if let Some(lang) = lang_of(&path, &types) {
            files.push((path, lang));
        }
    }
    let mut list = UsageList::default();
    let Ok(real_root) = root.canonicalize() else {
        return Ok(list);
    };
    let job = Job {
        root,
        real_root: &real_root,
        snap,
        query,
        types: &types,
        kind: Kind::parse(&query.kind),
    };
    let deadline = Instant::now() + time;
    let batch = pool_size() * 4;
    for (number, chunk) in files.chunks(batch).enumerate() {
        if stop() || Instant::now() >= deadline {
            list.truncated = Some("time".to_owned());
            return Ok(list);
        }
        let found = pool().run(chunk, |item| job.file(&item.0, item.1), || {});
        for (offset, usages) in found.into_iter().enumerate() {
            list.usages.extend(usages);
            let at = number * batch + offset;
            if list.usages.len() >= PAGE {
                let last = files.get(at).map(|item| item.0.clone());
                list.next = last.filter(|_| at + 1 < files.len());
                return Ok(list);
            }
        }
    }
    Ok(list)
}

#[cfg(test)]
#[path = "usages_tests.rs"]
mod tests;
