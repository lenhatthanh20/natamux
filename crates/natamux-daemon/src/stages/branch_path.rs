//! The path a task takes at a branch: its conditions are checked before the move into it.

use std::path::PathBuf;

use natamux_core::events::apply::complete_event;
use natamux_core::events::derive::enters_branch;
use natamux_core::events::schema::validate_task_event;
use natamux_core::js::iso_from_millis;
use natamux_proto::stages::schema::Step;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::files::working_dir;
use natamux_stages::paths::{PathInput, pick_path};
use serde_json::json;

use crate::stages::errors::StageResult;
use crate::stages::run::{EventInput, StageRun};
use crate::tasks::errors::TaskError;
use crate::tasks::helpers::position_of;
use crate::tasks::store::Applied;

impl StageRun {
    /// A move into a branch takes the first path whose condition holds. The conditions are
    /// checked here, before the move, and the event keeps the choice, so a replay of the log never
    /// runs them.
    pub fn with_path(&self, task_id: &str, mut input: EventInput) -> StageResult<EventInput> {
        let task = self.task(task_id)?;
        let steps = self.steps(&task)?;
        let position = position_of(&task);
        let mut probe = input.to_value();
        if let Some(map) = probe.as_object_mut() {
            map.insert("taskId".into(), json!(task_id));
            map.insert("at".into(), json!(iso_from_millis(self.now())));
        }
        let event = validate_task_event(&probe).map_err(TaskError::Invalid)?;
        let event = complete_event(&position, event, &steps, &Vec::new());
        let Some(branch) = enters_branch(&position, &event, &steps) else {
            input.payload.shift_remove("path");
            input.payload.shift_remove("because");
            return Ok(input);
        };
        // The conditions and their order come from the settings now, as names and gates do. A
        // path whose stages are all off now still runs for a task that has it, so it is checked.
        let current = self
            .settings(&task)
            .stages
            .into_iter()
            .find(|step| step.id() == branch.id);
        let checked = match current {
            Some(Step::Branch(current)) => current,
            _ => branch.clone(),
        };
        self.check_path_trust(&task, &checked)?;
        let folder = working_dir(self.data_dir(), &task.id, task.workspace.as_deref());
        let cwd = task
            .workspace
            .as_ref()
            .map_or_else(|| folder.clone(), PathBuf::from);
        let paths = branch.paths.iter().map(|path| path.id.clone()).collect();
        let labels = task.labels.clone();
        let picked = pick_path(
            &checked,
            &PathInput {
                folder,
                cwd,
                paths,
                labels,
            },
            &self.options.run_command,
        );
        // Only the daemon picks the path. The stage stays the one the event was for, though the
        // conditions took a while.
        let mut payload = event.payload;
        payload.shift_remove("path");
        payload.shift_remove("because");
        if let Some(path) = picked.path {
            payload.insert("path".into(), json!(path));
        }
        payload.insert("because".into(), json!(picked.because));
        input.payload = payload;
        Ok(input)
    }

    /// An event that may end a stage, with the path it takes at a branch it enters.
    pub fn apply_ending(&self, task_id: &str, input: EventInput) -> StageResult<Applied> {
        let input = self.with_path(task_id, input)?;
        self.apply(task_id, &input)
    }

    /// `--stages` may put a branch first, so no stage ends before it: the start of the task picks
    /// the path.
    pub(crate) fn enter_first_branch(&self, task: &Task, states: &[TaskState]) -> StageResult<()> {
        if !states.contains(&task.state) {
            return Ok(());
        }
        // The conditions read the worktree.
        if task.workspace.is_none() {
            self.state().waiting_for_workspace.insert(task.id.clone());
            return Ok(());
        }
        let input = EventInput::new("system", "stage.passed", json!({ "stage": task.stage }));
        let applied = self.apply_ending(&task.id, input)?;
        // The move starts the path on another thread. The agent a person picked counts only until
        // this start returns, so it waits for that thread.
        if applied.moved {
            self.wait_for_start(&task.id);
        }
        Ok(())
    }
}
