//! The work of the task service under its lock (`task-service.ts`). Messages are queued on the
//! bus here and sent by `TaskService` after the lock is let go.

use std::path::PathBuf;
use std::sync::Arc;

use natamux_core::events::apply::apply_task_event;
use natamux_core::events::apply::complete_event;
use natamux_core::events::schema::validate_task_event;
use natamux_core::js::iso_from_millis;
use natamux_core::stages::terminal_lane::pinned_terminals_of;
use natamux_core::tasks::dependencies::makes_cycle;
use natamux_core::tasks::inputs::{apply_event_input, update_task_input_for};
use natamux_core::tasks::task::validate_task;
use natamux_proto::events::task_event::{StoredEvent, TaskEvent};
use natamux_proto::stages::schema::Step;
use natamux_proto::tasks::slot_wait::follow_slot_wait;
use natamux_proto::tasks::started_with::follow_start;
use natamux_proto::tasks::task::{EDITABLE_FIELDS, Task, TaskState};
use natamux_store::event_log::LoggedEvent;
use natamux_store::task_files::read_task_file;
use natamux_store::task_sync::TaskSync;
use serde_json::{Map, Value, json};

/// A task's workspace and project, for reads that need no more of the task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceRef {
    pub id: String,
    pub workspace: String,
    pub repo: Option<String>,
}

use crate::shared::event_bus::{DaemonMessage, EventBus};
use crate::shared::jobs::Clock;
use crate::tasks::errors::{TaskError, TaskResult};
use crate::tasks::helpers::{background_after, compare_text, move_task, position_of};
pub use crate::tasks::step_memo::SettingsOf;
use crate::tasks::step_memo::StepMemo;

#[path = "store_create.rs"]
mod create;
#[path = "store_lookups.rs"]
mod lookups;

pub use self::lookups::Blockers;

use self::create::{check_not_on_parent, ids};

/// A repository and the version of its stages, read before the lock.
pub type Catalog = (Option<String>, Option<String>);

pub type SubtaskLimitOf = Arc<dyn Fn(Option<&str>) -> usize + Send + Sync>;

/// What `applyEvent` gives.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    pub task: Task,
    pub accepted: bool,
    pub moved: bool,
}

pub struct Store {
    pub sync: TaskSync,
    pub bus: Arc<EventBus>,
    pub settings_of: SettingsOf,
    pub steps: Arc<StepMemo>,
    pub now: Clock,
    /// `agents.maxOpenSubtasks` of a repository. None: the default.
    pub subtask_limit_of: Option<SubtaskLimitOf>,
}

pub fn logged(event: TaskEvent, accepted: bool) -> LoggedEvent {
    LoggedEvent { event, accepted }
}

pub fn event_at(task_id: &str, source: &str, kind: &str, payload: Value, at: String) -> TaskEvent {
    TaskEvent {
        task_id: task_id.into(),
        source: source.into(),
        kind: kind.into(),
        at,
        payload: match payload {
            Value::Object(map) => map,
            _ => Map::new(),
        },
    }
}

pub fn task_value(task: &Task) -> Map<String, Value> {
    match serde_json::to_value(task) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// A task built in code, checked as `taskSchema.parse` does.
pub fn parse_task(fields: Map<String, Value>) -> TaskResult<Task> {
    Ok(validate_task(&Value::Object(fields))?)
}

impl Store {
    pub fn data_dir(&self) -> PathBuf {
        self.sync.data_dir().to_path_buf()
    }

    pub fn timestamp(&self) -> String {
        iso_from_millis((self.now)())
    }

    /// An event at the time now. Each call reads the clock once, as Node's `timestamp()`.
    pub fn event(&self, task_id: &str, source: &str, kind: &str, payload: Value) -> TaskEvent {
        event_at(task_id, source, kind, payload, self.timestamp())
    }

    pub fn publish(&self, message: DaemonMessage) {
        self.bus.enqueue(message);
    }

    /// The steps of a task, with each stage's settings from its repository.
    pub fn steps_of(&self, task: &Task) -> Vec<Step> {
        let version = self.steps.version(task.repo.as_deref());
        self.steps.steps(task, version.as_deref()).to_vec()
    }

    pub fn get_task(&mut self, task_id: &str) -> TaskResult<Task> {
        self.get_shared(task_id).map(Arc::unwrap_or_clone)
    }

    /// `get_task` as the pointer the store holds: no copy of the task.
    pub fn get_shared(&mut self, task_id: &str) -> TaskResult<Arc<Task>> {
        self.sync.check_file(task_id);
        self.find_shared(task_id)?
            .ok_or_else(|| TaskError::NotFound(task_id.into()))
    }

    pub fn find_task(&mut self, task_id: &str) -> TaskResult<Option<Task>> {
        Ok(self.find_shared(task_id)?.map(Arc::unwrap_or_clone))
    }

    /// Before init the map holds only the tasks this service wrote or read, so a task is looked
    /// for on disk too.
    pub fn find_shared(&mut self, task_id: &str) -> TaskResult<Option<Arc<Task>>> {
        if let Some(task) = self.sync.tasks.get(task_id) {
            return Ok(Some(Arc::clone(task)));
        }
        if self.sync.started {
            return Ok(None);
        }
        let read = read_task_file(&self.data_dir(), task_id)
            .map_err(|error| TaskError::Failed(error.to_string()))?;
        Ok(read.map(|task| self.sync.remember(task_id, task)))
    }

    /// Newest first, as the index lists them.
    pub fn list_tasks(&mut self, state: Option<TaskState>) -> Vec<Task> {
        self.sync.check_folder();
        let mut tasks: Vec<Task> = self
            .sync
            .tasks
            .values()
            .filter(|task| state.is_none_or(|state| task.state == state))
            .map(|task| (**task).clone())
            .collect();
        tasks.sort_by(|a, b| {
            compare_text(&b.updated_at, &a.updated_at).then_with(|| compare_text(&a.id, &b.id))
        });
        tasks
    }

    /// Whether the task exists, with no copy of it: a hook asks on every call.
    pub fn has_task(&mut self, task_id: &str) -> TaskResult<bool> {
        self.sync.check_file(task_id);
        if self.sync.tasks.contains_key(task_id) {
            return Ok(true);
        }
        Ok(self.find_task(task_id)?.is_some())
    }

    /// The id of the task with the longest workspace that `holds` accepts, then the first of
    /// `list_tasks`. No copy of the task: a hook looks for its task by folder on every call.
    pub fn id_in_workspace(&mut self, holds: impl Fn(&str) -> bool) -> Option<String> {
        self.sync.check_folder();
        self.id_in_workspace_known(holds)
    }

    /// As `id_in_workspace`, from the tasks in memory, with no folder pass: a hook must not pay
    /// for the scan of 2,000 files.
    pub fn id_in_workspace_known(&self, holds: impl Fn(&str) -> bool) -> Option<String> {
        self.sync
            .tasks
            .values()
            .filter(|task| task.workspace.as_deref().is_some_and(&holds))
            // The innermost workspace first: a worktree folder may be inside a main checkout.
            .min_by(|a, b| {
                let length = |task: &Task| task.workspace.as_deref().map_or(0, str::len);
                length(b)
                    .cmp(&length(a))
                    .then_with(|| compare_text(&b.updated_at, &a.updated_at))
                    .then_with(|| compare_text(&a.id, &b.id))
            })
            .map(|task| task.id.clone())
    }

    /// The tasks that have a workspace, in the order of `list_tasks`, without copying whole
    /// tasks: diff stats read this on every refresh, and notes can be large.
    pub fn workspace_list(&mut self) -> Vec<WorkspaceRef> {
        self.sync.check_folder();
        let mut refs: Vec<(&str, WorkspaceRef)> = self
            .sync
            .tasks
            .values()
            .filter_map(|task| {
                let workspace = task.workspace.clone()?;
                let found = WorkspaceRef {
                    id: task.id.clone(),
                    workspace,
                    repo: task.repo.clone(),
                };
                Some((task.updated_at.as_str(), found))
            })
            .collect();
        refs.sort_by(|(a_at, a), (b_at, b)| {
            compare_text(b_at, a_at).then_with(|| compare_text(&a.id, &b.id))
        });
        refs.into_iter().map(|(_, found)| found).collect()
    }

    pub fn list_events(&mut self, task_id: &str) -> TaskResult<Vec<StoredEvent>> {
        self.get_task(task_id)?;
        self.sync.list_events(task_id).map_err(TaskError::Failed)
    }

    /// Changes the details of a task. Logs `task.edited` with the names of the fields that
    /// changed, and writes nothing when none did.
    pub fn update_task(&mut self, task_id: &str, raw: Option<&Value>) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let input = update_task_input_for(raw, &task.labels)?;
        if let Some(depends_on) = input.get("dependsOn") {
            let depends_on = ids(Some(depends_on));
            self.check_dependencies(task_id, &depends_on)?;
            if let Some(parent) = &task.parent_id {
                check_not_on_parent(parent, &depends_on)?;
            }
        }
        let before = task_value(&task);
        let mut next = before.clone();
        for (key, value) in input {
            // Null clears a field, as a task without it never had it.
            if value.is_null() {
                next.remove(&key);
            } else {
                next.insert(key, value);
            }
        }
        let changed: Vec<&str> = EDITABLE_FIELDS
            .into_iter()
            .filter(|field| next.get(*field) != before.get(*field))
            .collect();
        if changed.is_empty() {
            return Ok(task);
        }
        let event = self.event(
            task_id,
            "human",
            "task.edited",
            json!({ "fields": changed }),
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
        Ok(Arc::unwrap_or_clone(updated))
    }

    fn check_dependencies(&mut self, task_id: &str, depends_on: &[String]) -> TaskResult<()> {
        self.sync.check_folder();
        // Only the ids and their dependencies: no copy of every task.
        let tasks = &self.sync.tasks;
        let unknown: Vec<&str> = depends_on
            .iter()
            .filter(|id| !tasks.values().any(|task| &task.id == *id))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            return Err(TaskError::Edit(format!(
                "No such task: {}",
                unknown.join(", ")
            )));
        }
        let edges: Vec<(String, Vec<String>)> = tasks
            .values()
            .map(|task| (task.id.clone(), task.depends_on.clone()))
            .collect();
        if makes_cycle(task_id, depends_on, &edges) {
            return Err(TaskError::Edit(
                "These dependencies would make a loop. A task cannot wait for itself".into(),
            ));
        }
        Ok(())
    }

    pub fn apply_event(&mut self, task_id: &str, raw: Option<&Value>) -> TaskResult<Applied> {
        self.apply_event_on(task_id, raw, None)
    }

    /// `apply_event` with the stages of a repository read before the lock, used while the task
    /// is still in that repository.
    pub fn apply_event_on(
        &mut self,
        task_id: &str,
        raw: Option<&Value>,
        catalog: Option<&Catalog>,
    ) -> TaskResult<Applied> {
        let (task, accepted, moved) = self.apply_shared(task_id, raw, catalog)?;
        Ok(Applied {
            task: Arc::unwrap_or_clone(task),
            accepted,
            moved,
        })
    }

    /// `apply_event_on` with the task as the pointer the store and the message hold: the task is
    /// copied once, into its new version, and only when the event is accepted.
    pub fn apply_shared(
        &mut self,
        task_id: &str,
        raw: Option<&Value>,
        catalog: Option<&Catalog>,
    ) -> TaskResult<(Arc<Task>, bool, bool)> {
        let task = self.get_shared(task_id)?;
        let mut input = apply_event_input(raw)?;
        let steps = match catalog {
            Some((repo, version)) if *repo == task.repo => {
                self.steps.steps(&task, version.as_deref())
            }
            _ => {
                let version = self.steps.version(task.repo.as_deref());
                self.steps.steps(&task, version.as_deref())
            }
        };
        // Read only when needed: an event that names its terminal and no stage, such as a bell.
        let payload = input
            .get("payload")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let by_terminal =
            payload.get("terminal").is_some_and(Value::is_string) && !payload.contains_key("stage");
        let pinned = if by_terminal {
            self.get_shared(task_id)?;
            let events = self.sync.stage_starts(task_id).map_err(TaskError::Failed)?;
            pinned_terminals_of(events.iter().map(|stored| (stored.accepted, &stored.event)))
        } else {
            Vec::new()
        };
        input.insert("taskId".into(), json!(task_id));
        input.insert("at".into(), json!(self.timestamp()));
        let parsed = validate_task_event(&Value::Object(input))?;
        let position = position_of(&task);
        let event = complete_event(&position, parsed, &steps, &pinned);
        let applied = apply_task_event(&position, &event, &steps);
        let updated = if applied.accepted {
            let mut moved = move_task(&task, &applied.position, applied.moved, &event.at);
            (moved.background_since, moved.background_result_at) =
                background_after(&task, &event, applied.position.state);
            follow_slot_wait(&mut moved.slot_stages, &event.kind, &event.payload);
            follow_start(&mut moved.started_with, &event.kind, &event.payload);
            if moved.state.is_finished() {
                // The runner gives up the wait, so a task opened again does not wait.
                moved.slot_stages.clear();
            }
            moved.updated_at.clone_from(&event.at);
            Arc::new(moved)
        } else {
            task
        };
        self.sync.store(
            Arc::clone(&updated),
            &[logged(event.clone(), applied.accepted)],
            applied.accepted,
        )?;
        self.publish(DaemonMessage::TaskUpdated {
            task: Arc::clone(&updated),
            event,
            accepted: applied.accepted,
            moved: Some(applied.moved),
        });
        Ok((updated, applied.accepted, applied.moved))
    }
}
