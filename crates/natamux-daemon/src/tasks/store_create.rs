//! Creating a task (`createTask` of `task-service.ts`): its id, its first step and its files.

use std::sync::Arc;

use natamux_core::stages::position::first_position;
use natamux_core::tasks::inputs::create_task_input;
use natamux_core::tasks::task::split_task_id;
use natamux_proto::stages::resolve::{active_steps, resolve_steps, step_refs_of};
use natamux_proto::stages::schema::{Step, StepRef};
use natamux_proto::tasks::task::Task;
use natamux_store::attachments::{AttachmentFile, save_attachments};
use natamux_store::event_log::LoggedEvent;
use natamux_store::task_files::{list_task_ids, read_task_file};
use serde_json::{Map, Value, json};

use super::{Store, event_at, logged, parse_task};
use crate::shared::event_bus::DaemonMessage;
use crate::tasks::errors::{TaskError, TaskResult};
use crate::tasks::helpers::subtask_repo;

/// The sidebar nests subtasks under their parent; more open rows stop being readable.
pub const MAX_OPEN_SUBTASKS: usize = 5;

impl Store {
    /// The attachments are written before the task is published. A title that starts with an id,
    /// such as "ABC-12: Fix it", picks the id, unless `split_id` is false.
    pub fn create_task(
        &mut self,
        raw: Option<&Value>,
        attachments: &[AttachmentFile],
        split_id: bool,
    ) -> TaskResult<Task> {
        let mut input = create_task_input(raw)?;
        let parent_id = input
            .get("parentId")
            .and_then(Value::as_str)
            .map(str::to_string);
        let parent = match parent_id {
            Some(parent_id) => Some(self.check_parent(&parent_id)?),
            None => None,
        };
        if let Some(parent) = &parent {
            check_not_on_parent(&parent.id, &ids(input.get("dependsOn")))?;
            subtask_repo(parent, &mut input)?;
        }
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
        if let Some(id) = &id {
            let on_disk = read_task_file(&self.data_dir(), id)
                .map_err(|error| TaskError::Failed(error.to_string()))?;
            if self.sync.tasks.contains_key(id) || on_disk.is_some() {
                return Err(TaskError::Edit(format!("Task id {id} is already used")));
            }
        }
        let at = self.timestamp();
        let task = Arc::new(self.new_task(input, id, title, &at)?);
        self.store_new_task(&task, attachments, &at)?;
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

    /// Stores a new task, its creation and its attachments.
    fn store_new_task(
        &mut self,
        task: &Arc<Task>,
        attachments: &[AttachmentFile],
        at: &str,
    ) -> TaskResult<()> {
        let at = at.to_string();
        let created = event_at(&task.id, "system", "task.created", json!({}), at.clone());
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
    /// may have at most `MAX_OPEN_SUBTASKS` open subtasks, for every caller (design 6.3).
    fn check_parent(&mut self, parent_id: &str) -> TaskResult<Arc<Task>> {
        let parent = self
            .find_shared(parent_id)?
            .ok_or_else(|| TaskError::Edit(format!("No such task: {parent_id}")))?;
        if parent.parent_id.is_some() {
            return Err(TaskError::Edit(format!(
                "{parent_id} is a subtask; a subtask cannot have subtasks"
            )));
        }
        if self.blockers(&parent).open_subtasks.len() >= MAX_OPEN_SUBTASKS {
            return Err(TaskError::Conflict(format!(
                "{parent_id} has {MAX_OPEN_SUBTASKS} open subtasks, the most a task may have. \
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

/// The active steps that `picked` names (top-level ids: a group or branch comes whole), kept in
/// project order (design 6.4). A new order could break a stage that reads an earlier one's file.
fn picked_steps(picked: &[String], settings: &[Step]) -> TaskResult<Vec<Step>> {
    let active = active_steps(settings);
    let known: Vec<&str> = active.iter().map(Step::id).collect();
    let list = known.join(", ");
    let mut places = Vec::new();
    for id in picked {
        let Some(place) = known.iter().position(|each| *each == id.as_str()) else {
            return Err(TaskError::Edit(format!(
                "Unknown stage \"{id}\". Stages of this project: {list}."
            )));
        };
        places.push(place);
    }
    // A repeat is out of order too.
    if places.windows(2).any(|pair| pair.first() >= pair.last()) {
        return Err(TaskError::Edit(format!(
            "Stages must keep the project order: {list}."
        )));
    }
    let chosen: Vec<Step> = active
        .into_iter()
        .enumerate()
        .filter(|(place, _)| places.contains(place))
        .map(|(_, step)| step)
        .collect();
    Ok(resolve_steps(&step_refs_of(&chosen), settings))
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
