//! Reads that a hook or a stage start makes on every call, from the lookups the task store keeps
//! (`TaskSync::lookups`): no copy and no pass over every task.

use std::sync::Arc;

use natamux_core::tasks::dependencies::{open_of, waiting_on_by};
use natamux_proto::tasks::task::{Task, TaskState};

use super::Store;
use crate::tasks::errors::{TaskError, TaskResult};

/// What holds the next agent of a task.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Blockers {
    /// The tasks it depends on that are not done (`waiting_on`).
    pub waiting_on: Vec<String>,
    /// Its subtasks that are not done or cancelled (`open_subtasks`).
    pub open_subtasks: Vec<String>,
    /// Its done subtasks whose pull request is still open: the task's branch lacks their work.
    pub unmerged_subtasks: Vec<String>,
    /// Its done subtasks: their work may be in the remote copy of the task's branch.
    pub done_subtasks: Vec<String>,
}

impl Store {
    /// The blockers of `task`, from its dependencies and its subtasks in memory.
    pub fn blockers(&self, task: &Task) -> Blockers {
        let tasks = &self.sync.tasks;
        let state_of = |id: &str| tasks.get(id).map(|other| other.state);
        let children: Vec<&Task> = self
            .sync
            .lookups()
            .children_of(&task.id)
            .filter_map(|id| tasks.get(id))
            .map(|child| &**child)
            .collect();
        Blockers {
            waiting_on: waiting_on_by(task, state_of),
            open_subtasks: open_of(children.iter().copied()),
            unmerged_subtasks: children
                .iter()
                .filter(|child| child.state == TaskState::Done && child.has_open_pull_request())
                .map(|child| child.id.clone())
                .collect(),
            done_subtasks: children
                .iter()
                .filter(|child| child.state == TaskState::Done)
                .map(|child| child.id.clone())
                .collect(),
        }
    }

    /// The subtasks of a task in memory, from the lookups: no copy of every task.
    pub fn subtasks(&self, task_id: &str) -> Vec<Task> {
        let tasks = &self.sync.tasks;
        let lookups = self.sync.lookups();
        let children = lookups.children_of(task_id).filter_map(|id| tasks.get(id));
        children.map(|child| (**child).clone()).collect()
    }

    /// The id of the task whose workspace holds `cwd`, from the tasks in memory: the deepest
    /// folder first, as a worktree folder may be inside a main checkout.
    pub fn id_in_folder_known(&self, cwd: &str) -> Option<String> {
        self.sync.id_in_folder(cwd)
    }

    /// `id_in_folder_known` after the pass of the task folder, when one is due.
    pub fn id_in_folder(&mut self, cwd: &str) -> Option<String> {
        self.sync.check_folder();
        self.id_in_folder_known(cwd)
    }

    /// The task a hook is for: the one `header` names, else the one `by_folder` finds. None when
    /// there is none.
    pub fn task_by(
        &mut self,
        header: Option<&str>,
        by_folder: impl FnOnce(&Store) -> Option<String>,
    ) -> TaskResult<Option<Arc<Task>>> {
        if let Some(header) = header {
            match self.get_shared(header) {
                Ok(task) => return Ok(Some(task)),
                Err(TaskError::NotFound(_)) => {}
                Err(error) => return Err(error),
            }
        }
        let Some(id) = by_folder(&*self) else {
            return Ok(None);
        };
        match self.get_shared(&id) {
            Ok(task) => Ok(Some(task)),
            Err(TaskError::NotFound(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }
}
