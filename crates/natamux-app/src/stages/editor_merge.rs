//! Overwrite's merge: the person's edits saved over a settings file that changed on disk since it
//! was loaded. Top-level keys merge per key; `stages` merges per id of each stage, group, branch
//! and path, so an outside edit to a stage the person did not touch is kept.

use std::collections::{HashMap, HashSet};

use natamux_proto::stages::schema::Step;
use serde_json::Value;

use super::editor_draft::{RawSettings, read_steps, with_steps, without};

/// Owner id of the top-level list. Real ids are never empty (`fits_id_rule`).
const ROOT: &str = "";
/// The child list of a group, a branch and a path.
const KIDS: [&str; 3] = ["parallel", "paths", "stages"];
/// root > branch > path > group > stage; deeper means ids that cross kinds, so stop.
const MAX_DEPTH: usize = 8;

/// The settings to save over a file that changed on disk. `start` is the file as it was loaded,
/// `draft` the person's edits, `now` the file on disk.
///
/// - A top-level key the person changed takes the draft's value (a removed key goes); every other
///   key keeps the value of the file now.
/// - `stages` merges per id, also inside groups and branch paths:
///   - a node (stage, group, branch, path) the person did not change keeps its value now; one only
///     the person changed takes the draft's; one both changed merges per field, and on the same
///     field the draft wins;
///   - a list the person did not reorder, add to or remove from keeps the order now; else the
///     draft's order, with the stages added on disk put after their neighbour on disk;
///   - a node the person removed goes; one removed on disk goes too, unless the person edited it;
///   - a node moved by the person stays where the person put it.
/// - Stages that cannot be read on one side, or no `stages` on disk now: the draft's `stages` win
///   as a whole.
pub fn merge_changes(start: &RawSettings, draft: &RawSettings, now: &RawSettings) -> RawSettings {
    let merged = merge_keys(start, draft, now);
    let sides = [start, draft, now].map(|raw| read_steps(raw.get("stages")));
    let [Ok(start_steps), Ok(draft_steps), Ok(now_steps)] = sides else {
        return merged;
    };
    if start_steps == draft_steps {
        // The editor rewrites every stage; only a real edit counts, so the file keeps its stages.
        return match now.get("stages") {
            Some(stages) => {
                let mut next = merged;
                next.insert("stages".to_string(), stages.clone());
                next
            }
            None => without(&merged, "stages"),
        };
    }
    if !now.contains_key("stages") {
        // No stages on disk now (the key or the file is gone) reads as the default stages, and
        // nobody added those: the draft's `stages` win as a whole.
        return merged;
    }
    match merge_steps(&start_steps, &draft_steps, &now_steps) {
        Some(steps) => with_steps(&merged, &steps),
        None => merged,
    }
}

/// The per-key rule: keys the person changed since `start` take the draft's value; every other
/// key keeps the value of `now`.
fn merge_keys(start: &RawSettings, draft: &RawSettings, now: &RawSettings) -> RawSettings {
    let changed: Vec<&String> = start
        .keys()
        .chain(draft.keys())
        .filter(|key| start.get(*key) != draft.get(*key))
        .collect();
    let mut merged = RawSettings::new();
    for (key, value) in now {
        if !changed.contains(&key) {
            merged.insert(key.clone(), value.clone());
        } else if let Some(mine) = draft.get(key) {
            merged.insert(key.clone(), mine.clone());
        }
    }
    for key in changed {
        if let Some(mine) = draft.get(key)
            && !merged.contains_key(key)
        {
            merged.insert(key.clone(), mine.clone());
        }
    }
    merged
}

/// The merged steps, or None when a side has an id twice or the result cannot be read.
fn merge_steps(start: &[Step], draft: &[Step], now: &[Step]) -> Option<Vec<Step>> {
    let (start, draft, now) = (Tree::of(start)?, Tree::of(draft)?, Tree::of(now)?);
    let merge = Merge::new(&start, &draft, &now);
    read_steps(Some(&Value::Array(merge.list(ROOT, 0)))).ok()
}

/// The steps of one side, flat by id.
#[derive(Default)]
struct Tree {
    /// A node without its child list.
    own: HashMap<String, RawSettings>,
    /// Child ids in order, by owner id (`ROOT` for the top level).
    kids: HashMap<String, Vec<String>>,
    kids_key: HashMap<String, &'static str>,
    parent: HashMap<String, String>,
}

impl Tree {
    fn of(steps: &[Step]) -> Option<Tree> {
        let Value::Array(list) = serde_json::to_value(steps).ok()? else {
            return None;
        };
        let mut tree = Tree::default();
        tree.add(ROOT, &list)?;
        Some(tree)
    }

    /// None when an id is missing, empty or used twice: the merge matches nodes by id.
    fn add(&mut self, owner: &str, list: &[Value]) -> Option<()> {
        let mut ids = Vec::new();
        for item in list {
            let object = item.as_object()?;
            let id = object.get("id")?.as_str().filter(|id| !id.is_empty())?;
            if self.own.contains_key(id) {
                return None;
            }
            let key = KIDS
                .into_iter()
                .find(|key| object.get(*key).is_some_and(Value::is_array));
            let own = match key {
                Some(key) => without(object, key),
                None => object.clone(),
            };
            self.own.insert(id.to_string(), own);
            self.parent.insert(id.to_string(), owner.to_string());
            if let Some(key) = key {
                self.kids_key.insert(id.to_string(), key);
                self.add(id, object.get(key).and_then(Value::as_array)?)?;
            }
            ids.push(id.to_string());
        }
        self.kids.insert(owner.to_string(), ids);
        Some(())
    }
}

struct Merge<'a> {
    start: &'a Tree,
    draft: &'a Tree,
    now: &'a Tree,
    /// The ids the result holds.
    keep: HashSet<String>,
    /// The owner id each kept node goes under.
    home: HashMap<String, String>,
}

impl<'a> Merge<'a> {
    fn new(start: &'a Tree, draft: &'a Tree, now: &'a Tree) -> Merge<'a> {
        let mut merge = Merge {
            start,
            draft,
            now,
            keep: HashSet::new(),
            home: HashMap::new(),
        };
        let ids: Vec<&String> = draft.own.keys().chain(now.own.keys()).collect();
        for id in ids {
            let in_draft = draft.own.contains_key(id);
            let in_now = now.own.contains_key(id);
            let added_on_disk = in_now && !start.own.contains_key(id);
            if (in_draft && (in_now || merge.edited(id))) || added_on_disk {
                let home = merge.home_of(id);
                merge.home.insert(id.clone(), home);
                merge.keep.insert(id.clone());
            }
        }
        merge.drop_lost_homes();
        merge
    }

    /// The person added the node or changed its own value.
    fn edited(&self, id: &str) -> bool {
        self.draft
            .own
            .get(id)
            .is_some_and(|mine| self.start.own.get(id) != Some(mine))
    }

    /// The person's move wins; else the place on disk, else the place in the draft.
    fn home_of(&self, id: &str) -> String {
        let (was, mine) = (self.start.parent.get(id), self.draft.parent.get(id));
        let moved = was.is_some() && mine.is_some() && was != mine;
        let place = if moved {
            mine
        } else {
            self.now.parent.get(id).or(mine)
        };
        place.cloned().unwrap_or_default()
    }

    /// A node whose container is gone goes too, unless the person edited it: then it moves to
    /// the top level. Repeats, since a container may go because its own container went.
    fn drop_lost_homes(&mut self) {
        loop {
            let lost: Vec<String> = self
                .keep
                .iter()
                .filter(|id| {
                    self.home
                        .get(*id)
                        .is_some_and(|home| home != ROOT && !self.keep.contains(home))
                })
                .cloned()
                .collect();
            if lost.is_empty() {
                return;
            }
            for id in lost {
                if self.edited(&id) {
                    self.home.insert(id, ROOT.to_string());
                } else {
                    self.keep.remove(&id);
                }
            }
        }
    }

    fn belongs(&self, id: &str, owner: &str) -> bool {
        self.keep.contains(id) && self.home.get(id).is_some_and(|home| home == owner)
    }

    /// The child ids of `owner` in order: the draft's order when the person changed the list,
    /// else the order now; nodes missing from it go right after their nearest earlier
    /// neighbour (in the draft, then on disk), and nodes with no place there go last.
    fn ids(&self, owner: &str) -> Vec<String> {
        let start = self.start.kids.get(owner);
        let draft = self.draft.kids.get(owner);
        let now = self.now.kids.get(owner);
        let untouched = draft == start;
        let base = if untouched { now.or(draft) } else { draft };
        let mut ids: Vec<String> = base
            .into_iter()
            .flatten()
            .filter(|id| self.belongs(id, owner))
            .cloned()
            .collect();
        for side in [draft, now].into_iter().flatten() {
            for (index, id) in side.iter().enumerate() {
                if ids.contains(id) || !self.belongs(id, owner) {
                    continue;
                }
                let at = side[..index]
                    .iter()
                    .rev()
                    .find_map(|before| ids.iter().position(|kept| kept == before))
                    .map_or(0, |at| at + 1);
                ids.insert(at, id.clone());
            }
        }
        let mut rest: Vec<String> = self
            .keep
            .iter()
            .filter(|id| self.belongs(id, owner) && !ids.contains(*id))
            .cloned()
            .collect();
        rest.sort();
        ids.extend(rest);
        ids
    }

    fn list(&self, owner: &str, depth: usize) -> Vec<Value> {
        if depth > MAX_DEPTH {
            return Vec::new();
        }
        self.ids(owner)
            .iter()
            .filter_map(|id| self.node(id, depth))
            .collect()
    }

    fn node(&self, id: &str, depth: usize) -> Option<Value> {
        let none = RawSettings::new();
        let was = self.start.own.get(id).unwrap_or(&none);
        let mut own = match (self.draft.own.get(id), self.now.own.get(id)) {
            (Some(mine), Some(theirs)) => merge_keys(was, mine, theirs),
            (Some(only), None) | (None, Some(only)) => only.clone(),
            (None, None) => return None,
        };
        let key = self.draft.kids_key.get(id).or(self.now.kids_key.get(id));
        if let Some(key) = key {
            own.insert(key.to_string(), Value::Array(self.list(id, depth + 1)));
        }
        Some(Value::Object(own))
    }
}

#[cfg(test)]
#[path = "editor_merge_tests.rs"]
mod tests;
