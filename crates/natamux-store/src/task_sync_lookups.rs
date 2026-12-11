//! Lookups kept next to the tasks in memory, so a hook, a stage start, a create and a delete need
//! no pass over every task: the tasks by workspace folder, the subtasks and the dependents of a
//! task, and the numbers of the default ids.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use natamux_proto::tasks::task::Task;

use super::TaskSync;

type IdSets = HashMap<String, BTreeSet<String>>;

/// The parts of a path as the daemon's hooks compare folders (`hook_paths::parts_of`): `.` and
/// `..` resolved, and on Windows both slashes and any case.
pub fn folder_parts(path: &str) -> Vec<String> {
    let text = if cfg!(windows) {
        path.replace('\\', "/").to_lowercase()
    } else {
        path.to_string()
    };
    let mut parts: Vec<String> = Vec::new();
    for part in text.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other.to_string()),
        }
    }
    parts
}

/// The key of a workspace folder; None for a folder with no parts, which holds nothing.
fn folder_key(path: &str) -> Option<String> {
    let parts = folder_parts(path);
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The number of a default id ("T-0042" is 42).
fn number_of(id: &str) -> Option<u64> {
    id.strip_prefix("T-")?.parse().ok()
}

fn add_to(sets: &mut IdSets, key: &str, id: &str) {
    sets.entry(key.to_string())
        .or_default()
        .insert(id.to_string());
}

fn drop_from(sets: &mut IdSets, key: &str, id: &str) {
    if let Some(set) = sets.get_mut(key) {
        set.remove(id);
        if set.is_empty() {
            sets.remove(key);
        }
    }
}

#[derive(Default)]
pub struct TaskLookups {
    /// Task ids by workspace folder (`folder_key`).
    by_folder: IdSets,
    /// Subtask ids by parent id.
    children: IdSets,
    /// The ids of the tasks that depend on a task, by its id.
    dependents: IdSets,
    /// The number and id of each default id in memory, or seen in the task folder.
    numbers: BTreeSet<(u64, String)>,
}

impl TaskLookups {
    /// A task came into memory; `old` is the version it replaces.
    pub fn put(&mut self, old: Option<&Task>, new: &Task) {
        if let Some(old) = old {
            self.unlink(old);
        }
        if let Some(key) = new.workspace.as_deref().and_then(folder_key) {
            add_to(&mut self.by_folder, &key, &new.id);
        }
        if let Some(parent) = &new.parent_id {
            add_to(&mut self.children, parent, &new.id);
        }
        for id in &new.depends_on {
            add_to(&mut self.dependents, id, &new.id);
        }
        self.note_id(&new.id);
    }

    /// A task left memory, and its id counts no more.
    pub fn remove(&mut self, task: &Task) {
        self.unlink(task);
        self.forget_id(&task.id);
    }

    fn unlink(&mut self, task: &Task) {
        if let Some(key) = task.workspace.as_deref().and_then(folder_key) {
            drop_from(&mut self.by_folder, &key, &task.id);
        }
        if let Some(parent) = &task.parent_id {
            drop_from(&mut self.children, parent, &task.id);
        }
        for id in &task.depends_on {
            drop_from(&mut self.dependents, id, &task.id);
        }
    }

    /// A task id in memory or in the task folder, also of a file that cannot be read.
    pub fn note_id(&mut self, id: &str) {
        if let Some(number) = number_of(id) {
            self.numbers.insert((number, id.to_string()));
        }
    }

    pub fn forget_id(&mut self, id: &str) {
        if let Some(number) = number_of(id) {
            self.numbers.remove(&(number, id.to_string()));
        }
    }

    /// The highest number of a default id noted; 0 for none.
    pub fn highest_number(&self) -> u64 {
        self.numbers.last().map_or(0, |(number, _)| *number)
    }

    /// The ids of the tasks whose workspace is the deepest folder that holds `parts`, a path as
    /// `folder_parts` gives it.
    pub fn deepest_holding(&self, parts: &[String]) -> Option<&BTreeSet<String>> {
        (1..=parts.len())
            .rev()
            .find_map(|depth| self.by_folder.get(&parts[..depth].join("/")))
    }

    /// The ids of the subtasks of a task.
    pub fn children_of<'a>(&'a self, task_id: &str) -> impl Iterator<Item = &'a String> + use<'a> {
        self.children.get(task_id).into_iter().flatten()
    }

    /// The ids of the tasks that depend on a task.
    pub fn dependents_of<'a>(
        &'a self,
        task_id: &str,
    ) -> impl Iterator<Item = &'a String> + use<'a> {
        self.dependents.get(task_id).into_iter().flatten()
    }
}

impl TaskSync {
    /// The one way a task comes into memory, so the lookups stay in line with the map.
    pub(super) fn put(&mut self, task_id: &str, task: Arc<Task>) {
        let old = self.tasks.insert(task_id.to_string(), Arc::clone(&task));
        self.lookups.put(old.as_deref(), &task);
    }

    /// A task read from its file before `init`, kept as `init` would keep it.
    pub fn remember(&mut self, task_id: &str, task: Task) -> Arc<Task> {
        let task = Arc::new(task);
        self.put(task_id, Arc::clone(&task));
        task
    }

    pub fn lookups(&self) -> &TaskLookups {
        &self.lookups
    }

    /// The id of the task whose workspace holds `cwd`, with no pass over every task: the deepest
    /// folder, then the longest workspace text, the newest, then the first id.
    pub fn id_in_folder(&self, cwd: &str) -> Option<String> {
        let ids = self.lookups.deepest_holding(&folder_parts(cwd))?;
        ids.iter()
            .filter_map(|id| self.tasks.get(id))
            .min_by(|a, b| {
                let length = |task: &Task| task.workspace.as_deref().map_or(0, str::len);
                length(b)
                    .cmp(&length(a))
                    .then_with(|| b.updated_at.cmp(&a.updated_at))
                    .then_with(|| a.id.cmp(&b.id))
            })
            .map(|task| task.id.clone())
    }
}

#[cfg(test)]
#[path = "task_sync_lookups_tests.rs"]
mod tests;
