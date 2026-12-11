//! The resolved steps of a task, kept per (settings version of its project, its stage list), so a
//! hook does not copy the stage catalog and resolve it again.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

use natamux_proto::stages::resolve::resolve_steps;
use natamux_proto::stages::schema::{Step, StepRef};
use natamux_proto::tasks::task::Task;

/// The stages of a repository (`.natamux.json`); None is the default project.
pub type SettingsOf = Arc<dyn Fn(Option<&str>) -> Vec<Step> + Send + Sync>;

/// The version of the stages of a project; a new value after the settings file changes.
pub type VersionOf = Arc<dyn Fn(Option<&str>) -> String + Send + Sync>;

/// shortcut: all entries are dropped at this size, as a daemon sees a few dozen (version, stage
/// list) pairs; use an LRU when a real run shows churn.
const MAX_ENTRIES: usize = 256;

type Key = (Option<String>, String, u64);

pub struct StepMemo {
    settings_of: SettingsOf,
    version_of: OnceLock<VersionOf>,
    entries: Mutex<HashMap<Key, Arc<Vec<Step>>>>,
}

impl StepMemo {
    pub fn new(settings_of: SettingsOf) -> StepMemo {
        StepMemo {
            settings_of,
            version_of: OnceLock::new(),
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Without a version the steps are resolved every time, as for a test's own settings.
    pub fn set_version_of(&self, version_of: VersionOf) {
        let _ = self.version_of.set(version_of);
    }

    /// Read before `steps`. `steps` reads it again after the settings, and keeps the steps only
    /// when it did not change in between.
    pub fn version(&self, repo: Option<&str>) -> Option<String> {
        self.version_of.get().map(|version_of| version_of(repo))
    }

    pub fn steps(&self, task: &Task, version: Option<&str>) -> Arc<Vec<Step>> {
        let Some(version) = version else {
            return Arc::new(self.resolve(task));
        };
        let key = (task.repo.clone(), version.to_string(), stages_hash(task));
        if let Ok(entries) = self.entries.lock()
            && let Some(known) = entries.get(&key)
        {
            return Arc::clone(known);
        }
        let steps = Arc::new(self.resolve(task));
        // The file changed during the read: the steps may be newer than the key, and would be
        // served under the old version if the file went back to it.
        if self.version(task.repo.as_deref()).as_deref() != Some(version) {
            return steps;
        }
        if let Ok(mut entries) = self.entries.lock() {
            if entries.len() >= MAX_ENTRIES {
                entries.clear();
            }
            entries.insert(key, Arc::clone(&steps));
        }
        steps
    }

    fn resolve(&self, task: &Task) -> Vec<Step> {
        steps_in(task, &(self.settings_of)(task.repo.as_deref()))
    }
}

/// The steps of a task from `stages`, the settings of its repository.
pub fn steps_in(task: &Task, stages: &[Step]) -> Vec<Step> {
    let refs: Vec<StepRef> = task
        .stages
        .iter()
        .filter_map(|each| serde_json::from_value(each.clone()).ok())
        .collect();
    resolve_steps(&refs, stages)
}

fn stages_hash(task: &Task) -> u64 {
    let mut hasher = DefaultHasher::new();
    for stage in &task.stages {
        stage.to_string().hash(&mut hasher);
    }
    hasher.finish()
}
