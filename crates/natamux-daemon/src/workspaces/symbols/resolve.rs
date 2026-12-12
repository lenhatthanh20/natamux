//! Answers of the code index: where a name is defined (with the class chain of PHP and a ranking
//! by closeness to the file asked from) and the fuzzy search of Go to Symbol in Workspace
//! (T-0434). Pure: it reads a `Snapshot` and its kept maps (`maps.rs`) and nothing else.

use std::collections::HashSet;
use std::sync::Arc;

use natamux_proto::workspaces::symbols::{DefinitionQuery, SymbolHit, SymbolList};
use natamux_syntax::definitions::Kind;
use natamux_syntax::lookup::Want;
use natamux_syntax::php_facts::PhpClass;

use crate::workspaces::symbols::blobs::{BlobEntry, Def};
use crate::workspaces::symbols::maps::DefAt;
use crate::workspaces::symbols::parse::{Types, lang_of};
use crate::workspaces::symbols::worktree::Snapshot;

pub const MAX_DEFINITIONS: usize = 50;
pub const MAX_SEARCH: usize = 200;
const MAX_STEPS: usize = 20;

struct Found<'a> {
    rank: u8,
    path: &'a Arc<str>,
    def: &'a Def,
}

fn hit(path: &str, def: &Def, exact: bool) -> SymbolHit {
    SymbolHit {
        path: path.to_string(),
        row: def.row,
        column: def.column,
        text: def.text.to_string(),
        kind: def.kind.as_str().to_string(),
        container: def.container.as_deref().map(str::to_string),
        exact,
        line: None,
    }
}

fn fits(want: Want, kind: Kind) -> bool {
    match want {
        Want::Any => true,
        Want::Class => kind == Kind::Class,
        Want::Function => kind == Kind::Function,
        Want::Method => kind == Kind::Method,
        Want::Callable => matches!(kind, Kind::Function | Kind::Method),
        Want::Const => kind == Kind::Const,
        Want::Property => kind == Kind::Property,
        Want::File => kind == Kind::File,
    }
}

/// PHP does not tell `Foo` from `foo` for classes and functions.
fn name_is(lang: &str, def: &Def, name: &str) -> bool {
    if lang == "PHP" && matches!(def.kind, Kind::Class | Kind::Function) {
        def.name.eq_ignore_ascii_case(name)
    } else {
        &*def.name == name
    }
}

fn family(lang: &str) -> &str {
    match lang {
        "JavaScript" | "TypeScript" | "TSX" | "JSX" => "js",
        "C" | "C++" => "c",
        other => other,
    }
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn bare_include(mut path: &str) -> &str {
    loop {
        let shorter = path
            .strip_prefix("./")
            .or_else(|| path.strip_prefix("../"))
            .or_else(|| path.strip_prefix('/'));
        match shorter {
            Some(rest) => path = rest,
            None => return path,
        }
    }
}

/// What the ranking compares to: the file asked from.
struct Context<'a> {
    from: &'a str,
    includes: Vec<&'a str>,
    family: Option<&'a str>,
}

impl<'a> Context<'a> {
    fn new(snap: &'a Snapshot, from: &'a str, types: &Types) -> Context<'a> {
        let file = snap.maps().by_path.get(from).copied();
        let includes: Vec<&str> = file
            .and_then(|file| snap.files.get(file as usize))
            .and_then(|(_, entry)| entry.facts.as_deref())
            .map(|facts| {
                facts
                    .includes
                    .iter()
                    .map(|i| bare_include(i))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        Context {
            from,
            includes,
            family: lang_of(from, types).map(|lang| family(lang.name)),
        }
    }

    /// 0 same file, 1 a file it requires, 2 same folder, 3 same language family, 4 the rest.
    fn rank(&self, path: &str, lang: &str) -> u8 {
        let required = |include: &&str| {
            path == *include
                || path
                    .strip_suffix(*include)
                    .is_some_and(|rest| rest.ends_with('/'))
        };
        if path == self.from {
            0
        } else if self.includes.iter().any(required) {
            1
        } else if dir_of(path) == dir_of(self.from) {
            2
        } else if self.family == Some(family(lang)) {
            3
        } else {
            4
        }
    }
}

#[derive(Clone, Copy)]
struct ClassRef<'a> {
    entry: &'a BlobEntry,
    path: &'a Arc<str>,
    class: &'a PhpClass,
}

/// The classes of `key` (a lower case full name), from the kept class map.
fn classes_named<'a>(snap: &'a Snapshot, key: &str) -> Vec<ClassRef<'a>> {
    let Some(found) = snap.maps().classes.get(key) else {
        return Vec::new();
    };
    let class_at = |&(file, at): &(u32, u32)| {
        let (path, entry) = snap.files.get(file as usize)?;
        let class = entry.facts.as_deref()?.classes.get(at as usize)?;
        Some(ClassRef { entry, path, class })
    };
    found.iter().filter_map(class_at).collect()
}

/// The class, its traits, up its `extends` chain, then the `implements` of all of them. At most
/// `MAX_STEPS` classes, and a class that came before is not followed again (a loop ends).
fn chain<'a>(snap: &'a Snapshot, start: &str) -> Vec<ClassRef<'a>> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<ClassRef<'a>> = Vec::new();
    let mut steps = 0;
    let mut take = |name: &str, out: &mut Vec<ClassRef<'a>>| -> Vec<ClassRef<'a>> {
        let key = name.trim_start_matches('\\').to_ascii_lowercase();
        if steps >= MAX_STEPS || !seen.insert(key.clone()) {
            return Vec::new();
        }
        steps += 1;
        let found = classes_named(snap, &key);
        out.extend(found.iter().copied());
        found
    };
    let mut next = Some(start.to_string());
    while let Some(name) = next.take() {
        for class in take(&name, &mut out) {
            next = class.class.extends.clone();
            for used in &class.class.traits {
                take(used, &mut out);
            }
        }
    }
    for class in out.clone() {
        for interface in &class.class.implements {
            take(interface, &mut out);
        }
    }
    out
}

/// The declared return type of the call `Class::name()` or `name()`, from the PHP facts.
fn returned_class(snap: &Snapshot, query: &DefinitionQuery) -> Option<String> {
    let name = query.call_name.as_deref()?;
    let key = match &query.call_class {
        Some(class) => format!("{}::{name}", class.trim_start_matches('\\')),
        None => name.to_string(),
    };
    snap.maps().returns.get(&key.to_ascii_lowercase()).cloned()
}

/// The declared type of the property that the query names as the receiver (`$this->repo->find()`),
/// from the class or the first of its parents that declares it.
fn property_type(snap: &Snapshot, query: &DefinitionQuery) -> Option<String> {
    let (class, prop) = (query.prop_class.as_deref()?, query.prop_name.as_deref()?);
    for owner in chain(snap, class) {
        let key = format!("{}::{prop}", owner.class.name).to_ascii_lowercase();
        if let Some(found) = snap.maps().props.get(&key) {
            return Some(found.clone());
        }
    }
    None
}

/// The class with this full name, as the definition of a class name in the code.
fn class_named<'a>(snap: &'a Snapshot, full: &str) -> Vec<Found<'a>> {
    let key = full.trim_start_matches('\\').to_ascii_lowercase();
    let mut found = Vec::new();
    for owner in classes_named(snap, &key) {
        let short = owner.class.name.rsplit('\\').next().unwrap_or_default();
        let is_it = |def: &&Def| def.kind == Kind::Class && def.name.eq_ignore_ascii_case(short);
        if let Some(def) = owner.entry.defs.iter().find(is_it) {
            found.push(Found {
                rank: 0,
                path: owner.path,
                def,
            });
        }
    }
    found
}

fn file_hit(path: &str, exact: bool) -> SymbolHit {
    SymbolHit {
        path: path.to_string(),
        row: 0,
        column: 0,
        text: path.to_string(),
        kind: Kind::File.as_str().to_string(),
        container: None,
        exact,
        line: None,
    }
}

/// The indexed files that an include path names, closest first.
fn files_named(snap: &Snapshot, query: &DefinitionQuery, types: &Types) -> SymbolList {
    let wanted = bare_include(&query.name);
    if wanted.is_empty() {
        return SymbolList::default();
    }
    let ctx = Context::new(snap, &query.from, types);
    let mut found: Vec<(u8, &Arc<str>)> = Vec::new();
    for (path, entry) in &snap.files {
        let rest = path.strip_suffix(wanted);
        if rest.is_some_and(|rest| rest.is_empty() || rest.ends_with('/')) {
            found.push((ctx.rank(path, entry.lang), path));
        }
    }
    found.sort();
    let truncated = found.len() > MAX_DEFINITIONS;
    found.truncate(MAX_DEFINITIONS);
    let exact = found.len() == 1;
    SymbolList {
        hits: found
            .iter()
            .map(|(_, path)| file_hit(path, exact))
            .collect(),
        truncated,
    }
}

fn in_chain<'a>(
    snap: &'a Snapshot,
    class: &str,
    query: &DefinitionQuery,
    want: Want,
) -> Vec<Found<'a>> {
    for owner in chain(snap, class) {
        let short = owner.class.name.rsplit('\\').next().unwrap_or_default();
        let defs: Vec<Found<'a>> = owner
            .entry
            .defs
            .iter()
            .filter(|def| {
                fits(want, def.kind)
                    && *def.name == query.name
                    && def
                        .container
                        .as_deref()
                        .is_some_and(|c| c.eq_ignore_ascii_case(short))
            })
            .map(|def| Found {
                rank: 0,
                path: owner.path,
                def,
            })
            .collect();
        if !defs.is_empty() {
            return defs;
        }
    }
    Vec::new()
}

/// Every definition of the name and kind, from the kept name maps, in file order.
fn scan<'a>(
    snap: &'a Snapshot,
    query: &DefinitionQuery,
    want: Want,
    ctx: &Context<'_>,
) -> Vec<Found<'a>> {
    let maps = snap.maps();
    let exact = maps.by_name.get(query.name.as_str());
    let exact = exact.and_then(|&at| maps.names.get(at));
    let key = query.name.to_ascii_lowercase();
    let lower = maps.by_lower.get(key.as_str());
    let mut places: Vec<DefAt> = exact.map(|name| name.defs.clone()).unwrap_or_default();
    places.extend(lower.into_iter().flatten().copied());
    places.sort_unstable();
    places.dedup();
    let mut found = Vec::new();
    for (file, at) in places {
        let Some((path, entry)) = snap.files.get(file as usize) else {
            continue;
        };
        let Some(def) = entry.defs.get(at as usize) else {
            continue;
        };
        if fits(want, def.kind) && name_is(entry.lang, def, &query.name) {
            let rank = ctx.rank(path, entry.lang);
            found.push(Found { rank, path, def });
        }
    }
    found
}

fn listed(mut found: Vec<Found<'_>>, exact: bool) -> SymbolList {
    found.sort_by(|a, b| (a.rank, a.path, a.def.row).cmp(&(b.rank, b.path, b.def.row)));
    let truncated = found.len() > MAX_DEFINITIONS;
    found.truncate(MAX_DEFINITIONS);
    let exact = exact && found.len() == 1;
    SymbolList {
        hits: found.iter().map(|f| hit(f.path, f.def, exact)).collect(),
        truncated,
    }
}

/// Where `query.name` is defined. A class that the syntax names (or a call whose return type is
/// declared) is searched first, through its chain; a hit there is `exact`. Else every definition
/// of the name and kind, closest first.
pub fn definitions(snap: &Snapshot, query: &DefinitionQuery, types: &Types) -> SymbolList {
    let want = Want::parse(&query.want);
    if want == Want::File {
        return files_named(snap, query, types);
    }
    if let (Want::Class, Some(full)) = (want, query.class.as_deref()) {
        let found = class_named(snap, full);
        if !found.is_empty() {
            return listed(found, true);
        }
    }
    let class = (query.class.clone())
        .or_else(|| property_type(snap, query))
        .or_else(|| query.self_class.clone())
        .or_else(|| returned_class(snap, query));
    if let Some(class) = class {
        let found = in_chain(snap, &class, query, want);
        if !found.is_empty() {
            return listed(found, true);
        }
    }
    let ctx = Context::new(snap, &query.from, types);
    let found = scan(snap, query, want, &ctx);
    let unique = found.len() == 1;
    listed(found, unique)
}

/// 0 the name is the query, 1 starts with it, 2 holds it, 3 holds its letters in order.
/// `lower` is the kept lower case of `name`.
fn fuzzy(query: &str, letters: &[char], name: &str, lower: &str) -> Option<u8> {
    let mut chars = name.chars().flat_map(char::to_lowercase);
    for letter in letters {
        chars.find(|c| c == letter)?;
    }
    Some(if lower == query {
        0
    } else if lower.starts_with(query) {
        1
    } else if lower.contains(query) {
        2
    } else {
        3
    })
}

/// The definitions whose name fuzzy-matches `query`, best first. An empty query gives none.
/// Each distinct name is matched once.
pub fn search(snap: &Snapshot, query: &str) -> SymbolList {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return SymbolList::default();
    }
    let letters: Vec<char> = query.chars().collect();
    let mut matched: Vec<(u8, usize, &Arc<str>, &Def, DefAt)> = Vec::new();
    for name in &snap.maps().names {
        let Some(score) = fuzzy(&query, &letters, &name.name, &name.lower) else {
            continue;
        };
        for &(file, at) in &name.defs {
            let Some((path, entry)) = snap.files.get(file as usize) else {
                continue;
            };
            if let Some(def) = entry.defs.get(at as usize) {
                matched.push((score, def.name.len(), path, def, (file, at)));
            }
        }
    }
    // The place last: the order of the old walk over the files for equal keys.
    matched
        .sort_unstable_by(|a, b| (a.0, a.1, a.2, a.3.row, a.4).cmp(&(b.0, b.1, b.2, b.3.row, b.4)));
    let truncated = matched.len() > MAX_SEARCH;
    matched.truncate(MAX_SEARCH);
    SymbolList {
        hits: matched
            .iter()
            .map(|(_, _, path, def, _)| hit(path, def, false))
            .collect(),
        truncated,
    }
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "resolve_old_tests.rs"]
mod old;
