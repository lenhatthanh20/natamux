//! The change lists of a workspace, one per scope: the files that differ from the last commit, or
//! from the commit where the branch left its base (the whole branch).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use futures::executor::block_on;
use natamux_git::branch_changes::{list_branch_changes, merge_base};
use natamux_git::branches::{branch_exists, list_branches};
use natamux_git::changes::list_changes;
use natamux_git::exec::{GitError, current_branch};
use natamux_git::graph::start_ref;
use natamux_proto::workspaces::changes::ChangeScope;
use natamux_proto::workspaces::workspace::ChangeEntry;

use crate::workspaces::changes::lock;
use crate::workspaces::errors::{WorkspaceError, WorkspaceResult};
use crate::workspaces::service::WorkspaceService;

/// A change list with its paths indexed. Readers share it: a lookup copies no list.
pub struct KeptChanges {
    pub entries: Vec<ChangeEntry>,
    /// The commit the files are compared with: `HEAD`, or a hash. The old side comes from it.
    pub from: String,
    by_path: HashMap<String, usize>,
}

impl KeptChanges {
    pub fn new(from: &str, entries: Vec<ChangeEntry>) -> KeptChanges {
        let mut by_path = HashMap::with_capacity(entries.len());
        for (at, entry) in entries.iter().enumerate() {
            // The first entry of a path, as a search from the start finds it.
            by_path.entry(entry.path.clone()).or_insert(at);
        }
        KeptChanges {
            entries,
            from: from.to_string(),
            by_path,
        }
    }

    pub fn get(&self, path: &str) -> Option<&ChangeEntry> {
        self.by_path.get(path).and_then(|at| self.entries.get(*at))
    }
}

/// What the caches of the lists and the diffs are keyed by: the scopes of a task differ.
pub(crate) fn scope_key(task_id: &str, scope: ChangeScope) -> String {
    format!("{task_id}\0{}", scope.name())
}

/// What tells the base of a task's branch.
struct BaseFacts {
    repo_dir: PathBuf,
    parent: Option<String>,
}

impl BaseFacts {
    /// Where the work of the branch starts, as for a new workspace: the parent's branch for a
    /// subtask, else the default branch; the remote copy when the local branch is behind it.
    fn base(&self, workspace: &Path) -> Result<String, GitError> {
        // A subtask can work in the folder of its parent, on the same branch.
        let own = current_branch(workspace);
        let parent = self
            .parent
            .clone()
            .filter(|parent| own.as_ref() != Some(parent))
            .filter(|parent| branch_exists(&self.repo_dir, parent));
        let branch = match parent {
            Some(parent) => parent,
            None => list_branches(&self.repo_dir)?
                .default_branch
                .ok_or_else(|| GitError("There is no branch to compare with".into()))?,
        };
        Ok(start_ref(&self.repo_dir, &branch).unwrap_or(branch))
    }
}

/// `base`: None compares with the last commit.
fn read_list(workspace: &Path, base: Option<BaseFacts>) -> Result<KeptChanges, GitError> {
    let Some(base) = base else {
        return Ok(KeptChanges::new("HEAD", list_changes(workspace, true)?));
    };
    let from = merge_base(workspace, &base.base(workspace)?)?;
    let entries = list_branch_changes(workspace, &from)?;
    Ok(KeptChanges::new(&from, entries))
}

impl WorkspaceService {
    /// The files of the workspace that differ from its last commit, with the lines of each.
    /// `fresh` reads git now, and the answer replaces the kept one.
    pub fn changes(&self, task_id: &str, fresh: bool) -> WorkspaceResult<Vec<ChangeEntry>> {
        let list = self.change_list(task_id, ChangeScope::Uncommitted, fresh)?;
        Ok(list.entries.clone())
    }

    /// The files of `scope`, shared: no copy of the list.
    pub fn change_list(
        &self,
        task_id: &str,
        scope: ChangeScope,
        fresh: bool,
    ) -> WorkspaceResult<Arc<KeptChanges>> {
        let workspace = self.workspace_of(task_id)?;
        let base = match scope {
            ChangeScope::Uncommitted => None,
            ChangeScope::Branch => Some(self.base_facts(task_id)?),
        };
        let key = scope_key(task_id, scope);
        if fresh {
            self.reads.changes.forget(Some(&key));
        }
        let diffs = Arc::clone(&self.reads.diffs);
        let name = key.clone();
        let read = self.reads.changes.get(&key, move || async move {
            let list = read_list(&workspace, base);
            // After the read, so a diff kept from before it is never shown beside this list.
            lock(&diffs).remove(&name);
            list.map(Arc::new)
        });
        Ok(block_on(read)?)
    }

    fn base_facts(&self, task_id: &str) -> WorkspaceResult<BaseFacts> {
        let task = self.tasks.get_task(task_id)?;
        let parent = match &task.parent_id {
            Some(parent_id) => self.tasks.get_task(parent_id)?.branch,
            None => None,
        };
        Ok(BaseFacts {
            repo_dir: self.repo_dir_of(task.repo.as_deref())?,
            parent,
        })
    }

    /// A file of the list of `scope`, and the commit its old side comes from. The kept list
    /// first: the dashboard asks for the changes and a diff at the same moment. A file that
    /// changed after that list was read gets one fresh read.
    pub(crate) fn changed_file(
        &self,
        task_id: &str,
        scope: ChangeScope,
        path: &str,
    ) -> WorkspaceResult<(ChangeEntry, String)> {
        for fresh in [false, true] {
            let list = self.change_list(task_id, scope, fresh)?;
            if let Some(change) = list.get(path) {
                return Ok((change.clone(), list.from.clone()));
            }
        }
        Err(WorkspaceError::NotChanged(path.to_string()))
    }
}
