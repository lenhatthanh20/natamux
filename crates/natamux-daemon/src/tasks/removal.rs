//! Deleting a task and everything stored with it (`deleteTask` of `task-service.ts`).

use std::collections::BTreeSet;
use std::sync::Arc;

use natamux_proto::tasks::task::Task;
use serde_json::{Value, json};

use crate::shared::event_bus::DaemonMessage;
use crate::tasks::errors::{TaskError, TaskResult};
use crate::tasks::helpers::compare_text;
use crate::tasks::purge::{mark_deleting, purge_task_files, unmark_deleting};
use crate::tasks::store::{Store, logged, parse_task, task_value};

impl Store {
    /// Removes the task and everything stored with it. A workspace is refused here: the caller
    /// removes that first, so a worktree is never left behind with no task.
    pub fn delete_task(&mut self, task_id: &str) -> TaskResult<Vec<Task>> {
        let task = self.get_task(task_id)?;
        if task.workspace.is_some() {
            return Err(TaskError::Edit(format!("{task_id} still has a workspace")));
        }
        let related = self.detach(task_id)?;
        self.remove_stored_task(task_id)?;
        self.publish(DaemonMessage::TaskDeleted {
            task_id: task_id.into(),
        });
        Ok(related)
    }

    /// A deleted task must not stay as a parent or a dependency of the tasks that remain. Only
    /// its subtasks and dependents are read, from the lookups of the store, in the order of
    /// `list_tasks`.
    fn detach(&mut self, task_id: &str) -> TaskResult<Vec<Task>> {
        // As `list_tasks` did: a task edited by hand is seen once the folder pass is due.
        self.sync.check_folder();
        let lookups = self.sync.lookups();
        let ids: BTreeSet<&String> = lookups
            .children_of(task_id)
            .chain(lookups.dependents_of(task_id))
            .collect();
        let mut others: Vec<Arc<Task>> = ids
            .into_iter()
            .filter_map(|id| self.sync.tasks.get(id).cloned())
            .filter(|other| other.id != task_id)
            .collect();
        others.sort_by(|a, b| {
            compare_text(&b.updated_at, &a.updated_at).then_with(|| compare_text(&a.id, &b.id))
        });
        let mut changed = Vec::new();
        for other in others {
            let mut fields = Vec::new();
            let mut next = task_value(&other);
            if other.parent_id.as_deref() == Some(task_id) {
                next.insert("parentId".into(), Value::Null);
                fields.push("parentId");
            }
            if other.depends_on.iter().any(|id| id == task_id) {
                // A new task can get the id of a deleted one.
                for (key, ids) in [
                    ("dependsOn", &other.depends_on),
                    ("startedWith", &other.started_with),
                ] {
                    let kept: Vec<&String> = ids.iter().filter(|id| *id != task_id).collect();
                    next.insert(key.into(), json!(kept));
                }
                fields.push("dependsOn");
            }
            if fields.is_empty() {
                continue;
            }
            let event = self.event(
                &other.id,
                "system",
                "task.edited",
                json!({ "fields": fields }),
            );
            next.insert("updatedAt".into(), json!(event.at));
            let updated = Arc::new(parse_task(next)?);
            self.sync
                .store(Arc::clone(&updated), &[logged(event.clone(), true)], true)?;
            self.publish(DaemonMessage::TaskUpdated {
                task: Arc::clone(&updated),
                event,
                accepted: true,
                moved: None,
            });
            changed.push(Arc::unwrap_or_clone(updated));
        }
        Ok(changed)
    }

    /// Restartable: the marker goes first and last, so a crash in between is finished by
    /// `sweep_orphans` at the next start.
    fn remove_stored_task(&mut self, task_id: &str) -> TaskResult<()> {
        // A write of the task left for after the lock would bring its file back.
        self.sync.settle(task_id);
        let data_dir = self.data_dir();
        mark_deleting(&data_dir, task_id)?;
        purge_task_files(&data_dir, task_id)?;
        self.sync
            .index()
            .delete_task(task_id)
            .map_err(TaskError::Failed)?;
        self.sync.forget(task_id);
        unmark_deleting(&data_dir, task_id)?;
        Ok(())
    }
}
