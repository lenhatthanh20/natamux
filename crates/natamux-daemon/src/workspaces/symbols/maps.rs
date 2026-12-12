//! The lookup maps of one snapshot of a worktree's code index (T-0438 B-E4): built once per
//! refresh, on the first request that needs them, so Go to Definition and Go to Symbol no longer
//! walk every definition with allocations per request.

use std::collections::HashMap;
use std::sync::Arc;

use natamux_syntax::definitions::Kind;

use crate::workspaces::symbols::blobs::BlobEntry;

/// A definition: the index of its file in the snapshot, then its index in that file's `defs`.
pub type DefAt = (u32, u32);

/// One distinct name with its definitions, in file order.
pub struct Name {
    pub name: Arc<str>,
    pub lower: Box<str>,
    pub defs: Vec<DefAt>,
}

#[derive(Default)]
pub struct Maps {
    /// The distinct names, in the order they first came.
    pub names: Vec<Name>,
    /// An exact name: its index in `names`.
    pub by_name: HashMap<Arc<str>, usize>,
    /// PHP classes and functions by ASCII lower case name: PHP does not tell `Foo` from `foo`.
    pub by_lower: HashMap<Box<str>, Vec<DefAt>>,
    /// A path: its first file.
    pub by_path: HashMap<Arc<str>, u32>,
    /// PHP classes by lower case full name: (file, index in `facts.classes`).
    pub classes: HashMap<String, Vec<(u32, u32)>>,
    /// The first declared return type of `Class::name` or `name`, by lower case key.
    pub returns: HashMap<String, String>,
    /// The declared type of `Class::prop`, by lower case key.
    pub props: HashMap<String, String>,
}

/// Whether a definition is found by its name in any letter case.
pub fn ignores_case(lang: &str, kind: Kind) -> bool {
    lang == "PHP" && matches!(kind, Kind::Class | Kind::Function)
}

impl Maps {
    pub fn build(files: &[(Arc<str>, Arc<BlobEntry>)]) -> Maps {
        let mut maps = Maps::default();
        for (file, (path, entry)) in files.iter().enumerate() {
            let file = file as u32;
            maps.by_path.entry(Arc::clone(path)).or_insert(file);
            for (at, def) in entry.defs.iter().enumerate() {
                let found = (file, at as u32);
                maps.add_name(&def.name, found);
                if ignores_case(entry.lang, def.kind) {
                    let key: Box<str> = def.name.to_ascii_lowercase().into();
                    maps.by_lower.entry(key).or_default().push(found);
                }
            }
            maps.add_facts(file, entry);
        }
        maps
    }

    fn add_name(&mut self, name: &Arc<str>, found: DefAt) {
        if let Some(&at) = self.by_name.get(name)
            && let Some(known) = self.names.get_mut(at)
        {
            known.defs.push(found);
            return;
        }
        self.by_name.insert(Arc::clone(name), self.names.len());
        self.names.push(Name {
            name: Arc::clone(name),
            lower: name.to_lowercase().into(),
            defs: vec![found],
        });
    }

    fn add_facts(&mut self, file: u32, entry: &BlobEntry) {
        let Some(facts) = entry.facts.as_deref() else {
            return;
        };
        for (at, class) in facts.classes.iter().enumerate() {
            let key = class.name.to_ascii_lowercase();
            let place = (file, at as u32);
            self.classes.entry(key).or_default().push(place);
        }
        for (from, class) in &facts.returns {
            let key = from.to_ascii_lowercase();
            self.returns.entry(key).or_insert_with(|| class.clone());
        }
        for (from, class) in &facts.props {
            let key = from.to_ascii_lowercase();
            self.props.entry(key).or_insert_with(|| class.clone());
        }
    }
}
