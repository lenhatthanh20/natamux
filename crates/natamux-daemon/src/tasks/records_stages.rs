//! The writers of a task's stage choices: workflow, CI and skip marks (`task-records.ts`).

use natamux_core::stages::position::step_index;
use natamux_proto::stages::capabilities::{
    can_run_workflow, offers_ci, offers_workflow, stage_name,
};
use natamux_proto::stages::position::path_of;
use natamux_proto::stages::schema::{Stage, StageKind, Step};
use natamux_proto::tasks::task::Task;
use serde_json::json;

use crate::tasks::errors::{TaskError, TaskResult};
use crate::tasks::store::Store;

impl Store {
    fn stage_of(&self, task: &Task, stage_id: &str) -> TaskResult<(Vec<Step>, Stage)> {
        let steps = self.steps_of(task);
        let stage = steps
            .iter()
            .flat_map(Step::stages)
            .find(|each| each.id == stage_id)
            .cloned()
            .ok_or_else(|| TaskError::Edit(format!("{} has no stage \"{stage_id}\"", task.id)))?;
        Ok((steps, stage))
    }

    /// Chooses whether a stage of the task runs as a workflow, from its next start.
    pub fn set_workflow(&mut self, task_id: &str, stage_id: &str, on: bool) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let (_, stage) = self.stage_of(&task, stage_id)?;
        if on && !offers_workflow(&stage) {
            return Err(TaskError::Edit(format!(
                "The {} stage cannot run with a workflow. Turn it on for the stage in the project settings first",
                stage_name(&stage)
            )));
        }
        let kind = task
            .agent
            .as_deref()
            .map(natamux_agents::custom::agent_kind);
        if on && !can_run_workflow(kind.as_deref()) {
            return Err(TaskError::Edit(format!(
                "Only Claude Code can run a workflow; {task_id} uses {}",
                task.agent.as_deref().unwrap_or("null")
            )));
        }
        let stages = toggle(&task.workflow_stages, stage_id, on);
        if stages.len() == task.workflow_stages.len() {
            return Ok(task);
        }
        let event = self.event(
            task_id,
            "human",
            "stage.workflow-set",
            json!({ "stage": stage_id, "on": on }),
        );
        let updated = Task {
            workflow_stages: stages,
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Whether the stage waits for CI before it passes. The project settings must offer it.
    pub fn set_ci(&mut self, task_id: &str, stage_id: &str, on: bool) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let (_, stage) = self.stage_of(&task, stage_id)?;
        crate::tasks::records_ci::refuse_ci_on(&self.data_dir(), task_id, on)?;
        if on && !offers_ci(&stage) {
            return Err(TaskError::Edit(format!(
                "The {} stage cannot be checked on CI. Turn it on for the stage in the project settings first",
                stage_name(&stage)
            )));
        }
        let before = task.ci_stages.clone().unwrap_or_default();
        let stages = toggle(&before, stage_id, on);
        if stages.len() == before.len() {
            return Ok(task);
        }
        let event = self.event(
            task_id,
            "human",
            "stage.ci-set",
            json!({ "stage": stage_id, "on": on }),
        );
        let updated = Task {
            ci_stages: Some(stages),
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }

    /// Marks a later stage to skip. The current stage has its own Skip; a mark comes off at any
    /// stage, but not once the task is over.
    pub fn set_skip(&mut self, task_id: &str, stage_id: &str, on: bool) -> TaskResult<Task> {
        let task = self.get_task(task_id)?;
        let (steps, stage) = self.stage_of(&task, stage_id)?;
        if task.state.is_finished() {
            return Err(TaskError::Edit(format!(
                "{task_id} is {}, so it has no stage left to skip",
                task.state.name()
            )));
        }
        if on && stage.kind == StageKind::Context {
            return Err(TaskError::Edit(
                "The context stage comes first, so it cannot be skipped early".into(),
            ));
        }
        let target = step_index(&steps, stage_id);
        let at = step_index(&steps, &task.stage);
        // Stages of one path share the index of their branch.
        let place = |id: &str| path_of(&steps, id).map_or(0, |place| place.index);
        let earlier = place(stage_id) <= place(&task.stage);
        if on && (target < at || (target == at && earlier)) {
            return Err(TaskError::Edit(format!(
                "{task_id} is at or past the {} stage. Use Skip on the current stage",
                stage_name(&stage)
            )));
        }
        let before = task.skip_stages.clone().unwrap_or_default();
        let stages = toggle(&before, stage_id, on);
        if stages.len() == before.len() {
            return Ok(task);
        }
        let event = self.event(
            task_id,
            "human",
            "stage.skip-set",
            json!({ "stage": stage_id, "on": on }),
        );
        let updated = Task {
            skip_stages: Some(stages),
            updated_at: event.at.clone(),
            ..task
        };
        self.record(updated, event)
    }
}

/// `[...new Set([...list, id])]` or the list without `id`.
fn toggle(list: &[String], id: &str, on: bool) -> Vec<String> {
    if on {
        let mut next = list.to_vec();
        if !next.iter().any(|each| each == id) {
            next.push(id.into());
        }
        let mut seen = std::collections::HashSet::new();
        next.retain(|each| seen.insert(each.clone()));
        next
    } else {
        list.iter().filter(|each| *each != id).cloned().collect()
    }
}
