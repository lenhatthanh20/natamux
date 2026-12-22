//! A start of a task that has an agent already. The prompt goes to that agent, and never into a
//! turn, a dialog or the owner's unsent text: a paste joins that text, and its Enter answers the
//! dialog.

use natamux_agents::custom::has_adapter;
use natamux_core::stages::terminal_lane::stage_of_terminal;
use natamux_proto::stages::position::step_to_run;
use natamux_proto::stages::schema::Stage;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::{RESUMED_STATES, lane_state, run_by_agent};
use serde_json::json;

use crate::agents::notices::HOLD_MS;
use crate::agents::parent_verbs::queue_prompt;
use crate::agents::runner::OwnAgent;
use crate::stages::errors::{StageError, StageResult, action};
use crate::stages::run::StageRun;
use crate::terminals::limits::MAIN_TERMINAL;
use crate::workspaces::setup_script::WORKSPACE_WARNING_EVENT;

/// What a start did.
#[derive(Debug)]
pub struct Started {
    pub task: Task,
    /// An agent runs already, and the prompt waits for its next idle.
    pub queued: bool,
    /// This start made the workspace, so its agent is new also when the prompt is queued.
    pub made: bool,
}

impl StageRun {
    pub(super) fn started(&self, task_id: &str, queued: bool) -> StageResult<Started> {
        let task = self.task(task_id)?;
        Ok(Started {
            task,
            queued,
            made: false,
        })
    }

    /// The prompt goes to the agent that runs, else to one that is paused, which goes on with its
    /// conversation. With none, the picked agent starts in Shell 1. `by`: the task whose agent
    /// asks for it; None: a person.
    pub(super) fn prompt_or_start(
        &self,
        task_id: &str,
        agent: &str,
        prompt: Option<&str>,
        by: Option<&str>,
    ) -> StageResult<Started> {
        let task = self.task(task_id)?;
        let runs = |terminal: &str| self.agent_runs(task_id, terminal);
        if let Some(terminal) = self.shell_where(&task, &runs) {
            let queued = match prompt.filter(|prompt| !prompt.trim().is_empty()) {
                Some(prompt) => self.prompt_running(&task, &terminal, prompt, by)?,
                None => false,
            };
            return self.started(task_id, queued);
        }
        let paused = |terminal: &str| self.agent_paused(task_id, terminal);
        if let Some(prompt) = prompt
            && let Some(terminal) = self.shell_where(&task, &paused)
            && self.wake_paused(task_id, &terminal, prompt)?
        {
            return self.started(task_id, false);
        }
        let task =
            self.options
                .agents
                .start(task_id, agent, prompt, None, None, &OwnAgent::default())?;
        self.note_launch(task_id, MAIN_TERMINAL, agent);
        Ok(Started {
            task,
            queued: false,
            made: false,
        })
    }

    /// Shell 1 when `fits` says so, else the shell of a stage at work: a stage can have a shell of
    /// its own, so Shell 1 alone does not tell whether the task has an agent.
    fn shell_where(&self, task: &Task, fits: &dyn Fn(&str) -> bool) -> Option<String> {
        if fits(MAIN_TERMINAL) {
            return Some(MAIN_TERMINAL.to_string());
        }
        // A task at an unknown stage has no lane, and still takes a prompt.
        let step = self.step_of(task).ok()?;
        let at_work = |stage: &&Stage| {
            run_by_agent(stage) && RESUMED_STATES.contains(&lane_state(task, &step, &stage.id))
        };
        step.stages()
            .into_iter()
            .filter(at_work)
            .filter_map(|stage| self.terminal_of(task, &stage.id).ok())
            .find(|terminal| fits(terminal))
    }

    fn agent_paused(&self, task_id: &str, terminal: &str) -> bool {
        let open = self.options.open_shells.as_ref();
        let agent = open.and_then(|open| open.agent_of(task_id, terminal));
        agent.is_some_and(|agent| self.paused_session(task_id, terminal, &agent).is_some())
    }

    /// Gives a prompt to the agent that runs in a terminal: at once, or through the typing queue
    /// (true). The queue types only at an idle, so a prompt it would keep for ever is refused.
    fn prompt_running(
        &self,
        task: &Task,
        terminal: &str,
        prompt: &str,
        by: Option<&str>,
    ) -> StageResult<bool> {
        let terminals = &self.options.terminals;
        let id = task.id.as_str();
        let state = self.state_in(task, terminal);
        // An agent that still loads loses the keys.
        let free = !terminals.has_draft(id, terminal)
            && !terminals.typed_within(id, terminal, HOLD_MS)
            && terminals.ready_at(id, terminal).is_none();
        let queued = match state {
            TaskState::Running => true,
            TaskState::Idle => by.is_some() || !free,
            // Its agent waits at its prompt, and no idle comes before somebody acts.
            TaskState::Failed => false,
            _ => by.is_some(),
        };
        if queued {
            if by.is_none()
                && let Some(agent) = self.agent_in(id, terminal)
                && !has_adapter(&agent)
            {
                return Err(action(format!(
                    "{agent} runs in {id}, and Natamux cannot tell when it is idle, so the \
                     prompt was not sent. Type it in the terminal of {id}"
                )));
            }
            queue_prompt(&self.options.tasks, id, terminal, prompt, by)?;
            return Ok(true);
        }
        if state == TaskState::NeedsInput {
            return Err(action(format!(
                "{id} waits for an answer, so the prompt was not sent. Answer in its terminal or \
                 resume the stage, then send the prompt again"
            )));
        }
        if !free {
            return Err(action(format!(
                "The terminal of {id} has unsent text, or its agent still starts, so the prompt \
                 was not sent. Try again in a moment"
            )));
        }
        terminals.paste(id, prompt, terminal)?;
        Ok(false)
    }

    /// A start that waited failed long after its caller got an answer: the log tells why, and keeps
    /// the prompt.
    pub(super) fn log_unsent_prompt(&self, task_id: &str, prompt: &str, reason: &StageError) {
        let message = format!("The prompt was not sent: {reason}. Prompt: {prompt}");
        let warning = json!({ "kind": "prompt-not-sent", "message": message });
        if let Err(error) = self.record(task_id, WORKSPACE_WARNING_EVENT, warning) {
            eprintln!("The unsent prompt of {task_id} is not logged: {error}");
        }
    }

    /// The state of the stage that works in a terminal, else of the task, as the typing queue
    /// reads it.
    fn state_in(&self, task: &Task, terminal: &str) -> TaskState {
        if task.state.is_finished() {
            return task.state;
        }
        let lane = || {
            let steps = self.steps(task).ok()?;
            let step = step_to_run(&steps, &task.stage)?;
            let stage = stage_of_terminal(&steps, &step, terminal, &self.pinned(&task.id))?;
            Some(lane_state(task, &step, &stage.id))
        };
        lane().unwrap_or(task.state)
    }
}
