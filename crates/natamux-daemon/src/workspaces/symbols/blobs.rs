//! The blob layer of the code index of one project: what each git blob defines, shared by every
//! worktree of the project and kept on disk as `symbols/<repo>.2.jsonl`, one line per blob (T-0434).
//! Names and paths are interned: one `Arc<str>` copy per project.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::Arc;

use natamux_core::workspaces::private_dir::{append_options, private_dir, write_private};
use natamux_syntax::definitions::{Definition, Kind};
use natamux_syntax::languages::LANGS;
use natamux_syntax::php_facts::{PhpClass, PhpFacts};
use serde::Deserialize;
use serde_json::{Value, json};

/// A blob is parsed again for a language it was not parsed for.
pub type BlobKey = (Arc<str>, &'static str);

pub struct Def {
    pub name: Arc<str>,
    pub kind: Kind,
    pub container: Option<Arc<str>>,
    pub text: Box<str>,
    pub row: u32,
    pub column: u32,
}

/// What one file defines. `oid` is empty for a file that git has not stored yet.
pub struct BlobEntry {
    pub oid: Arc<str>,
    pub lang: &'static str,
    pub defs: Vec<Def>,
    pub facts: Option<Box<PhpFacts>>,
}

impl BlobEntry {
    /// A rough size, for the memory log of the tests.
    pub fn approx_bytes(&self) -> usize {
        let defs: usize = self
            .defs
            .iter()
            .map(|def| std::mem::size_of::<Def>() + def.text.len())
            .sum();
        let facts = self.facts.as_ref().map_or(0, |facts| {
            let pairs = facts.uses.iter().chain(&facts.returns).chain(&facts.props);
            let text: usize = pairs.map(|(a, b)| a.len() + b.len() + 48).sum();
            text + facts.classes.len() * 120 + facts.includes.len() * 40
        });
        std::mem::size_of::<BlobEntry>() + defs + facts
    }
}

#[derive(Default)]
struct Interner(HashSet<Arc<str>>);

impl Interner {
    fn get(&mut self, text: &str) -> Arc<str> {
        if let Some(found) = self.0.get(text) {
            return Arc::clone(found);
        }
        let made: Arc<str> = Arc::from(text);
        self.0.insert(Arc::clone(&made));
        made
    }
}

pub struct BlobStore {
    file: Option<PathBuf>,
    by_oid: HashMap<Arc<str>, Vec<Arc<BlobEntry>>>,
    names: Interner,
    /// Lines in the file, also the ones a later line replaced.
    lines: usize,
    /// Lines after the last compaction, or the last one that was not needed.
    compacted: usize,
    /// The file was read.
    loaded: bool,
}

/// One line of the file, typed: read without a `Value` tree.
#[derive(Deserialize)]
struct Line {
    o: String,
    l: String,
    d: Vec<(String, String, Option<String>, String, u32, u32)>,
    #[serde(default)]
    f: Option<FactsLine>,
}

/// One class of a facts line: name, parent, interfaces, traits.
type ClassLine = (String, Option<String>, Vec<String>, Vec<String>);

#[derive(Deserialize)]
struct FactsLine {
    #[serde(default)]
    n: Option<String>,
    #[serde(default)]
    u: Vec<(String, String)>,
    #[serde(default)]
    c: Vec<ClassLine>,
    #[serde(default)]
    r: Vec<(String, String)>,
    #[serde(default)]
    i: Vec<String>,
    #[serde(default)]
    p: Vec<(String, String)>,
}

impl BlobStore {
    /// Reads the file when there is one. A line that cannot be read is left out.
    pub fn open(file: Option<PathBuf>) -> BlobStore {
        let mut store = BlobStore::later(file);
        store.load();
        store
    }

    /// A store whose file is read on the first `load` (T-0438 B-E2): the daemon start opens no
    /// index file.
    pub fn later(file: Option<PathBuf>) -> BlobStore {
        BlobStore {
            file,
            by_oid: HashMap::new(),
            names: Interner::default(),
            lines: 0,
            compacted: 0,
            loaded: false,
        }
    }

    /// Reads the file once, line by line.
    pub fn load(&mut self) {
        if std::mem::replace(&mut self.loaded, true) {
            return;
        }
        let Some(file) = self.file.as_ref().and_then(|file| File::open(file).ok()) else {
            return;
        };
        for line in BufReader::new(file).split(b'\n') {
            let Ok(line) = line else {
                break;
            };
            self.lines += 1;
            if let Some(entry) = serde_json::from_slice::<Line>(&line)
                .ok()
                .and_then(|line| self.entry_from(line))
            {
                self.insert(Arc::new(entry));
            }
        }
        self.compacted = self.len();
    }

    /// Whether the file grew to over twice its size after the last compaction (and `floor`), so
    /// the live blobs are worth working out (T-0438 B-E5).
    pub fn wants_compact(&self, floor: usize) -> bool {
        self.lines > floor.max(self.compacted * 2)
    }

    /// The project is removed: later adds and compacts no longer write the file.
    pub fn drop_file(&mut self) {
        self.file = None;
    }

    pub fn intern(&mut self, text: &str) -> Arc<str> {
        self.names.get(text)
    }

    pub fn get(&self, oid: &str, lang: &str) -> Option<Arc<BlobEntry>> {
        self.by_oid
            .get(oid)?
            .iter()
            .find(|entry| entry.lang == lang)
            .cloned()
    }

    pub fn len(&self) -> usize {
        self.by_oid.values().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.by_oid.is_empty()
    }

    pub fn approx_bytes(&self) -> usize {
        let entries: usize = self
            .by_oid
            .values()
            .flatten()
            .map(|entry| entry.approx_bytes())
            .sum();
        let names: usize = self.names.0.iter().map(|name| name.len() + 32).sum();
        entries + names
    }

    /// An entry with interned names. It is not in the store: `add` does that for a blob.
    pub fn make(
        &mut self,
        oid: &str,
        lang: &'static str,
        defs: Vec<Definition>,
        facts: Option<PhpFacts>,
    ) -> Arc<BlobEntry> {
        let defs = defs
            .into_iter()
            .map(|def| Def {
                name: self.names.get(&def.name),
                kind: def.kind,
                container: def.container.map(|name| self.names.get(&name)),
                text: def.text.into_boxed_str(),
                row: def.row,
                column: def.column,
            })
            .collect();
        Arc::new(BlobEntry {
            oid: self.names.get(oid),
            lang,
            defs,
            facts: facts.map(Box::new),
        })
    }

    fn insert(&mut self, entry: Arc<BlobEntry>) {
        let slot = self.by_oid.entry(Arc::clone(&entry.oid)).or_default();
        slot.retain(|old| old.lang != entry.lang);
        slot.push(entry);
    }

    /// Keeps the entries and appends them to the file.
    pub fn add(&mut self, entries: &[Arc<BlobEntry>]) -> std::io::Result<()> {
        let mut text = String::new();
        for entry in entries {
            text.push_str(&entry_json(entry).to_string());
            text.push('\n');
            self.lines += 1;
            self.insert(Arc::clone(entry));
        }
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(folder) = file.parent() {
            private_dir(folder)?;
        }
        append_options().open(file)?.write_all(text.as_bytes())
    }

    /// Rewrites the file with the live blobs only, when it holds more than twice as many lines
    /// (and at least `floor`). Gives whether it did.
    pub fn compact(&mut self, live: &HashSet<BlobKey>, floor: usize) -> bool {
        if self.lines <= floor.max(live.len() * 2) {
            self.compacted = self.lines;
            return false;
        }
        for entries in self.by_oid.values_mut() {
            entries.retain(|entry| live.contains(&(Arc::clone(&entry.oid), entry.lang)));
        }
        self.by_oid.retain(|_, entries| !entries.is_empty());
        self.lines = self.len();
        self.compacted = self.lines;
        let Some(file) = self.file.clone() else {
            return true;
        };
        let mut text = String::new();
        for entry in self.by_oid.values().flatten() {
            text.push_str(&entry_json(entry).to_string());
            text.push('\n');
        }
        let temp = file.with_extension("jsonl.tmp");
        if write_private(&temp, text.as_bytes()).is_ok() {
            // A failed rename leaves the old file, which is only larger.
            let _ = std::fs::rename(&temp, &file);
        }
        true
    }

    fn entry_from(&mut self, line: Line) -> Option<BlobEntry> {
        let lang = LANGS.iter().find(|lang| lang.name == line.l)?.name;
        let oid = self.names.get(&line.o);
        let defs = line
            .d
            .into_iter()
            .map(|(name, kind, container, text, row, column)| Def {
                name: self.names.get(&name),
                kind: Kind::parse(&kind),
                container: container.map(|name| self.names.get(&name)),
                text: text.into_boxed_str(),
                row,
                column,
            })
            .collect();
        Some(BlobEntry {
            oid,
            lang,
            defs,
            facts: line.f.map(facts_from).map(Box::new),
        })
    }
}

fn entry_json(entry: &BlobEntry) -> Value {
    let defs: Vec<Value> = entry
        .defs
        .iter()
        .map(|def| {
            json!([
                &*def.name,
                def.kind.as_str(),
                def.container.as_deref(),
                &*def.text,
                def.row,
                def.column
            ])
        })
        .collect();
    let mut line = json!({ "o": &*entry.oid, "l": entry.lang, "d": defs });
    if let (Some(facts), Some(map)) = (&entry.facts, line.as_object_mut()) {
        map.insert("f".to_string(), facts_json(facts));
    }
    line
}

fn facts_json(facts: &PhpFacts) -> Value {
    let classes: Vec<Value> = facts
        .classes
        .iter()
        .map(|c| json!([c.name, c.extends, c.implements, c.traits]))
        .collect();
    json!({
        "n": facts.namespace,
        "u": facts.uses,
        "c": classes,
        "r": facts.returns,
        "i": facts.includes,
        "p": facts.props,
    })
}

fn facts_from(line: FactsLine) -> PhpFacts {
    PhpFacts {
        namespace: line.n,
        uses: line.u,
        classes: line
            .c
            .into_iter()
            .map(|(name, extends, implements, traits)| PhpClass {
                name,
                extends,
                implements,
                traits,
            })
            .collect(),
        returns: line.r,
        includes: line.i,
        props: line.p,
    }
}

#[cfg(test)]
#[path = "blobs_tests.rs"]
mod tests;
