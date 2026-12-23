//! Creating a task (`createTask` of `task-service.ts`): its id, its first step and its files.

use std::sync::Arc;

use natamux_core::stages::position::first_position;
use natamux_core::tasks::inputs::create_task_input;
use natamux_core::tasks::task::split_task_id;
use natamux_proto::projects::agent_settings::DEFAULT_OPEN_SUBTASKS;
use natamux_proto::stages::resolve::{active_steps, resolve_steps, step_refs_of};
use natamux_proto::stages::schema::StepRef;
use natamux_proto::tasks::task::Task;
use natamux_store::attachments::{AttachmentFile, save_attachments};
use natamux_store::event_log::LoggedEvent;
use natamux_store::task_files::{list_task_ids, read_task_file};
use serde_json::{Map, Value, json};

use super::{Store, event_at, logged, parse_task};
use crate::shared::event_bus::DaemonMessage;
use crate::tasks::errors::{TaskError, TaskResult};
use crate::tasks::helpers::subtask_repo;
use crate::tasks::picked_steps::picked_steps;

/// What the agent of a subtask can do instead of making a subtask of its own.
const NESTING_NEXT: &str =
    "Its agent can ask the parent with natamux ask --to parent \"<question>\".";

impl Store {
    /// The attachments are written before the task is published. A title that starts with an id,
    /// such as "ABC-12: Fix it", picks the id, unless `split_id` is false. With the key of an open
    /// subtask of the same parent, gives that subtask back: its maker lost the first answer. With
    /// another title it is another piece of work, so the key is refused.
    pub fn create_task(
        &mut self,
        raw: Option<&Value>,
        attachments: &[AttachmentFile],
        split_id: bool,
    ) -> TaskResult<Task> {
        let mut input = create_task_input(raw)?;
        // Only a subtask keeps them: the terminal of the stage agent that made it, and its key.
        let terminal = input.remove("terminal");
        let key = input.remove("key");
        let parent_id = input
            .get("parentId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let title = input
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let (id, title) = if split_id {
            split_task_id(&title)
        } else {
            (None, title)
        };
        // Before the cap: nothing is made.
        if let (Some(parent_id), Some(key)) = (&parent_id, &key)
            && let Some(made) = self.open_subtask_with(parent_id, key)?
        {
            if made.title != title {
                return Err(TaskError::Conflict(format!(
                    "The open subtask {} ({}) has this key, so nothing was made. Use another key \
                     for another piece.",
                    made.id, made.title
                )));
            }
            return Ok(made);
        }
        let parent = match parent_id {
            Some(parent_id) => Some(self.check_parent(&parent_id)?),
            None => None,
        };
        if let Some(parent) = &parent {
            check_not_on_parent(&parent.id, &ids(input.get("dependsOn")))?;
            subtask_repo(parent, &mut input)?;
        }
        if let Some(id) = &id {
            let on_disk = read_task_file(&self.data_dir(), id)
                .map_err(|error| TaskError::Failed(error.to_string()))?;
            if self.sync.tasks.contains_key(id) || on_disk.is_some() {
                return Err(TaskError::Edit(format!("Task id {id} is already used")));
            }
        }
        let at = self.timestamp();
        let task = Arc::new(self.new_task(input, id, title, &at)?);
        let mut created = Map::new();
        if task.parent_id.is_some() {
            created.extend(terminal.map(|terminal| ("parentTerminal".to_string(), terminal)));
            created.extend(key.map(|key| ("key".to_string(), key)));
        }
        self.store_new_task(&task, attachments, &at, Value::Object(created))?;
        self.publish(DaemonMessage::TaskCreated {
            task: Arc::clone(&task),
        });
        Ok(Arc::unwrap_or_clone(task))
    }

    /// The new task at the first step of its project's stages.
    fn new_task(
        &self,
        mut input: Map<String, Value>,
        id: Option<String>,
        title: String,
        at: &str,
    ) -> TaskResult<Task> {
        // Stages that are off stay in the settings, but a new task does not get them.
        let repo = input
            .get("repo")
            .and_then(Value::as_str)
            .map(str::to_string);
        let settings = (self.settings_of)(repo.as_deref());
        let mode = input.remove("mode");
        let single = mode.as_ref().and_then(Value::as_str) == Some("single-agent");
        let steps = match (input.remove("stages"), single) {
            (Some(_), true) => {
                return Err(TaskError::Edit(
                    "Give stages or single-agent mode, not both.".into(),
                ));
            }
            (Some(picked), false) => picked_steps(&ids(Some(&picked)), &settings)?,
            (None, true) => resolve_steps(
                &[
                    StepRef::Stage("context".into()),
                    StepRef::Stage("agent".into()),
                ],
                &settings,
            ),
            (None, false) => active_steps(&settings),
        };
        let start = first_position(&steps);
        let lanes: Map<String, Value> = start
            .lanes
            .iter()
            .map(|(lane, state)| (lane.clone(), json!(state.name())))
            .collect();
        let id = match id {
            Some(id) => id,
            None => self.next_task_id(),
        };
        for (key, value) in [
            ("id", json!(id)),
            ("title", json!(title)),
            ("stage", json!(start.stage)),
            ("state", json!(start.state.name())),
            ("lanes", Value::Object(lanes)),
            (
                "stages",
                serde_json::to_value(step_refs_of(&steps)).unwrap_or(json!([])),
            ),
            ("stageSince", json!(at)),
            ("createdAt", json!(at)),
            ("updatedAt", json!(at)),
        ] {
            input.insert(key.into(), value);
        }
        parse_task(input)
    }

    fn open_subtask_with(&mut self, parent_id: &str, key: &Value) -> TaskResult<Option<Task>> {
        for task in self.subtasks(parent_id) {
            if task.state.is_finished() {
                continue;
            }
            let events = self.sync.list_events(&task.id).map_err(TaskError::Failed)?;
            let same = events.iter().any(|stored| {
                stored.event.kind == "task.created" && stored.event.payload.get("key") == Some(key)
            });
            if same {
                return Ok(Some(task));
            }
        }
        Ok(None)
    }

    /// Stores a new task, its creation (the event has the payload `created`) and its attachments.
    fn store_new_task(
        &mut self,
        task: &Arc<Task>,
        attachments: &[AttachmentFile],
        at: &str,
        created: Value,
    ) -> TaskResult<()> {
        let at = at.to_string();
        let created = event_at(&task.id, "system", "task.created", created, at.clone());
        self.sync
            .store(Arc::clone(task), &[logged(created, true)], true)?;
        save_attachments(&self.data_dir(), &task.id, attachments)?;
        if !attachments.is_empty() {
            let added: Vec<LoggedEvent> = attachments
                .iter()
                .map(|file| {
                    let payload = json!({ "name": file.name, "size": file.bytes.len() });
                    logged(
                        event_at(&task.id, "system", "attachment.added", payload, at.clone()),
                        true,
                    )
                })
                .collect();
            self.sync.store(Arc::clone(task), &added, false)?;
        }
        Ok(())
    }

    /// Subtasks are one level deep: the parent must exist and must not be a subtask itself. It
    /// may have at most `agents.maxOpenSubtasks` open subtasks, for every caller (design 6.3).
    pub(crate) fn check_parent(&mut self, parent_id: &str) -> TaskResult<Arc<Task>> {
        let parent = self
            .find_shared(parent_id)?
            .ok_or_else(|| TaskError::Edit(format!("No such task: {parent_id}")))?;
        if parent.parent_id.is_some() {
            return Err(TaskError::Edit(format!(
                "{parent_id} is a subtask; a subtask cannot have subtasks. {NESTING_NEXT}"
            )));
        }
        let most = self
            .subtask_limit_of
            .as_ref()
            .map_or(DEFAULT_OPEN_SUBTASKS, |limit| limit(parent.repo.as_deref()));
        let open = self.blockers(&parent).open_subtasks.len();
        if open >= most {
            let s = if open == 1 { "" } else { "s" };
            // More than the limit are open when the setting was made lower.
            let limit = if open == most {
                "the most"
            } else {
                "more than"
            };
            return Err(TaskError::Conflict(format!(
                "{parent_id} has {open} open subtask{s}, {limit} a task may have. \
                 Wait until one is done or cancelled."
            )));
        }
        Ok(parent)
    }

    fn next_task_id(&self) -> String {
        // Ids the user chose with another prefix do not move the default numbers. A task whose
        // file is gone stays in memory, so its id counts too.
        let highest = if self.sync.started {
            // Kept since init: no read of the folder and no pass over every task.
            self.sync.lookups().highest_number()
        } else {
            let on_disk = list_task_ids(&self.data_dir()).unwrap_or_default();
            self.sync
                .tasks
                .keys()
                .chain(on_disk.iter())
                .filter_map(|id| id.strip_prefix("T-"))
                .filter_map(|number| number.parse::<u64>().ok())
                .max()
                .unwrap_or(0)
        };
        format!("T-{:04}", highest + 1)
    }
}

/// The parent's next stage waits for its subtasks, so a subtask waiting for the parent would wait
/// forever.
pub(super) fn check_not_on_parent(parent_id: &str, depends_on: &[String]) -> TaskResult<()> {
    if depends_on.iter().any(|id| id == parent_id) {
        return Err(TaskError::Edit(
            "A subtask cannot depend on its parent".into(),
        ));
    }
    Ok(())
}

pub(super) fn ids(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|id| id.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}
