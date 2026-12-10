//! Answers of the code index: where a name is defined (with the class chain of PHP and a ranking
//! by closeness to the file asked from) and the fuzzy search of Go to Symbol in Workspace
//! (T-0434). Pure: it reads a `Snapshot` and nothing else.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use natamux_proto::workspaces::symbols::{DefinitionQuery, SymbolHit, SymbolList};
use natamux_syntax::definitions::Kind;
use natamux_syntax::lookup::Want;
use natamux_syntax::php_facts::PhpClass;

use crate::workspaces::symbols::blobs::{BlobEntry, Def};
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
        let includes: Vec<&str> = snap
            .files
            .iter()
            .find(|(path, _)| &**path == from)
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

/// The classes of every PHP file by lower case full name.
fn class_index(snap: &Snapshot) -> HashMap<String, Vec<ClassRef<'_>>> {
    let mut index: HashMap<String, Vec<ClassRef<'_>>> = HashMap::new();
    for (path, entry) in &snap.files {
        let Some(facts) = entry.facts.as_deref() else {
            continue;
        };
        for class in &facts.classes {
            let key = class.name.to_ascii_lowercase();
            index
                .entry(key)
                .or_default()
                .push(ClassRef { entry, path, class });
        }
    }
    index
}

/// The class, its traits, up its `extends` chain, then the `implements` of all of them. At most
/// `MAX_STEPS` classes, and a class that came before is not followed again (a loop ends).
fn chain<'a>(index: &HashMap<String, Vec<ClassRef<'a>>>, start: &str) -> Vec<ClassRef<'a>> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<ClassRef<'a>> = Vec::new();
    let mut steps = 0;
    let mut take = |name: &str, out: &mut Vec<ClassRef<'a>>| -> Vec<ClassRef<'a>> {
        let key = name.trim_start_matches('\\').to_ascii_lowercase();
        if steps >= MAX_STEPS || !seen.insert(key.clone()) {
            return Vec::new();
        }
        steps += 1;
        let found = index.get(&key).cloned().unwrap_or_default();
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
    snap.files
        .iter()
        .filter_map(|(_, entry)| entry.facts.as_deref())
        .flat_map(|facts| facts.returns.iter())
        .find(|(from, _)| from.eq_ignore_ascii_case(&key))
        .map(|(_, class)| class.clone())
}

fn in_chain<'a>(
    snap: &'a Snapshot,
    class: &str,
    query: &DefinitionQuery,
    want: Want,
) -> Vec<Found<'a>> {
    let index = class_index(snap);
    for owner in chain(&index, class) {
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

fn scan<'a>(
    snap: &'a Snapshot,
    query: &DefinitionQuery,
    want: Want,
    ctx: &Context<'_>,
) -> Vec<Found<'a>> {
    let mut found = Vec::new();
    for (path, entry) in &snap.files {
        for def in &entry.defs {
            if fits(want, def.kind) && name_is(entry.lang, def, &query.name) {
                let rank = ctx.rank(path, entry.lang);
                found.push(Found { rank, path, def });
            }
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
    let class = (query.class.clone())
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
fn fuzzy(query: &str, letters: &[char], name: &str) -> Option<u8> {
    let mut chars = name.chars().flat_map(char::to_lowercase);
    for letter in letters {
        chars.find(|c| c == letter)?;
    }
    let lower = name.to_lowercase();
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
pub fn search(snap: &Snapshot, query: &str) -> SymbolList {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return SymbolList::default();
    }
    let letters: Vec<char> = query.chars().collect();
    let mut matched: Vec<(u8, usize, &Arc<str>, &Def)> = Vec::new();
    for (path, entry) in &snap.files {
        for def in &entry.defs {
            if let Some(score) = fuzzy(&query, &letters, &def.name) {
                matched.push((score, def.name.len(), path, def));
            }
        }
    }
    matched.sort_unstable_by(|a, b| (a.0, a.1, a.2, a.3.row).cmp(&(b.0, b.1, b.2, b.3.row)));
    let truncated = matched.len() > MAX_SEARCH;
    matched.truncate(MAX_SEARCH);
    SymbolList {
        hits: matched
            .iter()
            .map(|(_, _, path, def)| hit(path, def, false))
            .collect(),
        truncated,
    }
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;
