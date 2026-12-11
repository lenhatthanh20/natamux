//! The answers of the code index before T-0438 B-E4: a walk over every definition per request.
//! Kept as test helpers, to prove the kept maps give the same answers.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use natamux_proto::workspaces::symbols::{DefinitionQuery, SymbolList};
use natamux_syntax::lookup::Want;

use super::{
    ClassRef, Context, Found, MAX_SEARCH, MAX_STEPS, bare_include, family, fits, hit, listed,
    name_is,
};
use crate::workspaces::symbols::blobs::Def;
use crate::workspaces::symbols::parse::{Types, lang_of};
use crate::workspaces::symbols::worktree::Snapshot;

fn context<'a>(snap: &'a Snapshot, from: &'a str, types: &Types) -> Context<'a> {
    let includes: Vec<&str> = snap
        .files
        .iter()
        .find(|(path, _)| &**path == from)
        .and_then(|(_, entry)| entry.facts.as_deref())
        .map(|facts| facts.includes.iter().map(|i| bare_include(i)).collect())
        .unwrap_or_default();
    Context {
        from,
        includes,
        family: lang_of(from, types).map(|lang| family(lang.name)),
    }
}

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
    let ctx = context(snap, &query.from, types);
    let mut found = Vec::new();
    for (path, entry) in &snap.files {
        for def in &entry.defs {
            if fits(want, def.kind) && name_is(entry.lang, def, &query.name) {
                let rank = ctx.rank(path, entry.lang);
                found.push(Found { rank, path, def });
            }
        }
    }
    let unique = found.len() == 1;
    listed(found, unique)
}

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
    // Stable, so equal keys keep the walk's order (the new search breaks ties by that order).
    matched.sort_by(|a, b| (a.0, a.1, a.2, a.3.row).cmp(&(b.0, b.1, b.2, b.3.row)));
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
