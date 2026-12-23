//! What a hook does to the lane of its terminal: the wait it finds, and the events it applies.

use std::sync::atomic::Ordering;

use natamux_agents::hooks::{NormalizedHook, SUBAGENT_END, Signal, Wait, plan_signal_events};
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Value, json};

use super::errors::HookError;
use super::failure_cause::tell_cause;
use super::hook_activity::is_before_tool;
use super::hook_service::HookService;
use super::hook_stages::Lane;
use super::hook_waits::wait_at_end;
use crate::tasks::errors::TaskError;
use crate::tasks::records::ActivityOptions;
use crate::terminals::limits::MAIN_TERMINAL;

fn name_of(hook: &NormalizedHook) -> Option<&str> {
    hook.details.get("hook").and_then(Value::as_str)
}

pub(super) fn ends_subagent(hook: &NormalizedHook) -> bool {
    name_of(hook) == Some(SUBAGENT_END)
}

impl HookService {
    /// The lane of a terminal. A finished task stays as it is, even with lanes left running: an
    /// agent reopened in it has a state of its own, as one on no stage.
    pub(super) fn lane_at(
        &self,
        task: &Task,
        terminal: Option<&str>,
    ) -> Result<Option<Lane>, HookError> {
        if task.state.is_finished() {
            return Ok(None);
        }
        let found = self.stages.lane_for(task, terminal);
        found.map_err(HookError::Failed)
    }

    /// A subagent ended, so a permission it still waits for is over: a denied call leaves no
    /// other hook. The turn of the main thread, its shell and the idle pause stay as they are.
    pub(super) fn subagent_ended(
        &self,
        task: &Task,
        hook: &NormalizedHook,
        agent: &str,
        terminal: Option<&str>,
    ) -> Result<Vec<&'static str>, HookError> {
        match self.lane_at(task, terminal)? {
            Some(lane) if lane.1 == TaskState::NeedsInput => {
                let shell = terminal.unwrap_or(MAIN_TERMINAL);
                self.move_lane(task, hook, agent, shell, lane)
            }
            _ => Ok(Vec::new()),
        }
    }

    /// Applies what `hook` means for a lane, and gives the events that did it.
    pub(super) fn move_lane(
        &self,
        task: &Task,
        hook: &NormalizedHook,
        agent: &str,
        shell: &str,
        (stage, state): Lane,
    ) -> Result<Vec<&'static str>, HookError> {
        let wait = if state == TaskState::NeedsInput {
            // Only the end of the log: a long task has thousands of events.
            let read = self.tasks.last_events(&task.id)?;
            let tail = |limit| read.read(limit).map_err(TaskError::Failed);
            wait_at_end(tail, &stage, &task.stage, shell, Some(hook))?
        } else {
            Wait::Answer
        };
        // A before-tool hook can fire before the permission card, so it is no proof of an answer.
        let before_permission = state == TaskState::NeedsInput
            && hook.signal == Signal::Activity
            && name_of(hook).is_some_and(is_before_tool);
        let plan = if before_permission {
            Vec::new()
        } else {
            plan_signal_events(state, wait, hook.signal, &hook.details)
        };
        let mut applied = Vec::new();
        let mut stages = None;
        for planned in plan {
            let mut payload = planned.payload.clone();
            payload.insert("stage".into(), Value::String(stage.clone()));
            if planned.kind == "agent.failed" {
                tell_cause(&mut payload, agent, self.resets.get());
            }
            let input = json!({
                "source": "agent",
                "type": planned.kind,
                "payload": Value::Object(payload),
            });
            let stages = stages.get_or_insert_with(|| self.tasks.catalog(task.repo.as_deref()));
            self.tasks.apply_event_in(&task.id, stages, Some(&input))?;
            self.changes.fetch_add(1, Ordering::SeqCst);
            applied.push(planned.kind);
        }
        // A hook that changes nothing still shows that a running agent is alive.
        // Judged on the copy this hook holds: a throttled sign of life takes no store lock.
        let options = ActivityOptions::default();
        if applied.is_empty()
            && self.tasks.activity_due(task, &options)
            && self.tasks.record_activity(&task.id, options)?
        {
            self.changes.fetch_add(1, Ordering::SeqCst);
        }
        Ok(applied)
    }
}
