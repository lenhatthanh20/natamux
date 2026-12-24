//! A start of a task that has an agent already. The prompt goes to that agent, and never into a
//! turn, a dialog or the owner's unsent text: a paste joins that text, and its Enter answers the
//! dialog.

use natamux_agents::custom::has_adapter;
use natamux_core::stages::terminal_lane::stage_of_terminal;
use natamux_proto::stages::position::step_to_run;
use natamux_proto::stages::schema::{Stage, Step};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::{RESUMED_STATES, lane_state, run_by_agent};
use serde_json::json;

use crate::agents::parent_verbs::queue_prompt;
use crate::agents::runner::OwnAgent;
use crate::stages::errors::{StageError, StageResult, action};
use crate::stages::picked_agent::{Pick, is_stopped};
use crate::stages::run::StageRun;
use crate::terminals::limits::MAIN_TERMINAL;
use crate::terminals::service_typing::Hold;
use crate::terminals::types::Menu;
use crate::workspaces::setup_script::WORKSPACE_WARNING_EVENT;

/// What a start did.
#[derive(Debug)]
pub struct Started {
    pub task: Task,
    /// An agent runs already, and the prompt waits for its next idle.
    pub queued: bool,
    /// The agent is new also when the prompt is queued: this start made the workspace, or the
    /// picked agent took the place of another one.
    pub new_agent: bool,
}

impl StageRun {
    pub(super) fn started(&self, task_id: &str, queued: bool) -> StageResult<Started> {
        let task = self.task(task_id)?;
        Ok(Started {
            task,
            queued,
            new_agent: false,
        })
    }

    /// A prompt for an agent that a person picked for a stage that stopped with another one: the
    /// picked agent starts there first, and the prompt waits for its next idle. None when no stage
    /// changes its agent.
    pub(super) fn take_over_with(
        &self,
        task_id: &str,
        pick: Pick<'_>,
        prompt: &str,
        by: Option<&str>,
    ) -> StageResult<Option<Started>> {
        let task = self.task(task_id)?;
        let Some(agent) = pick.agent.filter(|_| !prompt.trim().is_empty()) else {
            return Ok(None);
        };
        // A task at an unknown stage has no lane, and still takes a prompt.
        let Ok(step) = self.step_of(&task) else {
            return Ok(None);
        };
        // One agent gets the prompt, so the other stages of a group keep theirs.
        let stage = match pick.stage {
            Some(stage) => Some(stage.to_string()),
            None => self.stage_to_take_over(&task, &step, agent)?,
        };
        let Some(stage) = stage else {
            return Ok(None);
        };
        let pick = Pick {
            agent: Some(agent),
            stage: Some(&stage),
        };
        let before = self.state().start_work.get(task_id).cloned();
        let taken = self.resume_stopped(task_id, pick, false)?;
        let Some(terminal) = taken.first() else {
            return Ok(None);
        };
        self.wait_for_new_start(task_id, before.as_ref());
        if !self.agent_runs(task_id, terminal) {
            return Err(action(format!(
                "The picked agent did not start in {task_id}, so the prompt was not sent. The \
                 task's log says why"
            )));
        }
        let queued = self.prompt_running(&self.task(task_id)?, terminal, prompt, by)?;
        let started = self.started(task_id, queued)?;
        Ok(Some(Started {
            new_agent: true,
            ..started
        }))
    }

    /// The one stage that a pick with a prompt is for: the one whose agent would get the prompt
    /// now, unless that stage is over, else the first one that stopped with another agent.
    fn stage_to_take_over(
        &self,
        task: &Task,
        step: &Step,
        agent: &str,
    ) -> StageResult<Option<String>> {
        let asked = self.stage_for_prompt(task).filter(|stage| {
            let state = lane_state(task, step, stage);
            state == TaskState::Running || is_stopped(state)
        });
        if asked.is_some() {
            return Ok(asked);
        }
        for stage in step.stages() {
            if run_by_agent(stage) && is_stopped(lane_state(task, step, &stage.id)) {
                let terminal = self.terminal_of(task, &stage.id)?;
                if self.gives_way(&task.id, &terminal, agent) {
                    return Ok(Some(stage.id.clone()));
                }
            }
        }
        Ok(None)
    }

    /// The stage whose agent would get a prompt now. None when no agent of the step is there.
    fn stage_for_prompt(&self, task: &Task) -> Option<String> {
        let runs = |terminal: &str| self.agent_runs(&task.id, terminal);
        let paused = |terminal: &str| self.agent_paused(&task.id, terminal);
        let terminal = self
            .shell_where(task, &runs)
            .or_else(|| self.shell_where(task, &paused))?;
        self.stage_in(task, &terminal).map(|(_, stage)| stage.id)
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
        self.end_script_agent(task_id, MAIN_TERMINAL);
        let task =
            self.options
                .agents
                .start(task_id, agent, prompt, None, None, &OwnAgent::default())?;
        self.note_launch(task_id, MAIN_TERMINAL, agent);
        Ok(Started {
            task,
            queued: false,
            new_agent: false,
        })
    }

    /// Shell 1 when `fits` says so, else the shell of a stage at work: a stage can have a shell of
    /// its own, so Shell 1 alone does not tell whether the task has an agent. Shell 1 is never
    /// closed at a stage's end, so one whose stage in a group is done comes last.
    fn shell_where(&self, task: &Task, fits: &dyn Fn(&str) -> bool) -> Option<String> {
        let main = fits(MAIN_TERMINAL).then(|| MAIN_TERMINAL.to_string());
        let done =
            |(step, stage): (Step, Stage)| lane_state(task, &step, &stage.id) == TaskState::Done;
        let over = self.stage_in(task, MAIN_TERMINAL).is_some_and(done);
        if main.is_some() && !over {
            return main;
        }
        // A task at an unknown stage has no lane, and still takes a prompt.
        let Ok(step) = self.step_of(task) else {
            return main;
        };
        let at_work = |stage: &&Stage| {
            run_by_agent(stage) && RESUMED_STATES.contains(&lane_state(task, &step, &stage.id))
        };
        step.stages()
            .into_iter()
            .filter(at_work)
            .filter_map(|stage| self.terminal_of(task, &stage.id).ok())
            .find(|terminal| fits(terminal))
            .or(main)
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
        let id = task.id.as_str();
        let state = self.state_in(task, terminal);
        let hold = self.typing_hold(id, terminal);
        let queued = match state {
            TaskState::Running => true,
            TaskState::Idle => by.is_some() || hold.is_some(),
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
        match hold {
            None => {
                self.options.terminals.paste(id, prompt, terminal)?;
                Ok(false)
            }
            Some(Hold::Menu(Menu::PlanLimit)) => self.prompt_at_limit(task, terminal, prompt, by),
            Some(hold) => Err(action(format!(
                "The prompt was not sent to {id}, as {}. Try again after that",
                hold.why()
            ))),
        }
    }

    /// A prompt for an agent that shows the menu of its plan limit: it starts again on its session
    /// with the prompt. With no session to go on with, the prompt waits for its next idle.
    fn prompt_at_limit(
        &self,
        task: &Task,
        terminal: &str,
        prompt: &str,
        by: Option<&str>,
    ) -> StageResult<bool> {
        if self.end_at_limit(&task.id, terminal)
            && let Some((_, stage)) = self.stage_in(task, terminal)
            && self.relaunch(task, &stage, None, false, false, prompt)?
        {
            return Ok(false);
        }
        if !self.agent_runs(&task.id, terminal) {
            return Err(action(format!(
                "The agent of {} stopped at its plan limit and did not start again, so the prompt \
                 was not sent. The task's log says why",
                task.id
            )));
        }
        queue_prompt(&self.options.tasks, &task.id, terminal, prompt, by)?;
        Ok(true)
    }

    /// A start that waited for the setup script. `lanes`: the stages waited too. As in a new
    /// workspace with no script, they get their prompt first, then comes the person's own.
    pub(super) fn start_after_setup(
        &self,
        task_id: &str,
        pick: Pick<'_>,
        prompt: Option<&str>,
        by: Option<&str>,
        lanes: bool,
    ) -> StageResult<()> {
        let lanes = if lanes && prompt.is_some() {
            self.start_lanes_with(task_id, pick)
        } else {
            Ok(())
        };
        let started = lanes.and_then(|()| self.start_picked(task_id, pick, prompt, by));
        if let (Err(error), Some(prompt)) = (&started, prompt) {
            self.log_unsent_prompt(task_id, prompt, error);
        }
        started.map(|_| ())
    }

    /// A start that waited failed long after its caller got an answer: the log tells why, and keeps
    /// the prompt.
    fn log_unsent_prompt(&self, task_id: &str, prompt: &str, reason: &StageError) {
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
        match self.stage_in(task, terminal) {
            Some((step, stage)) => lane_state(task, &step, &stage.id),
            None => task.state,
        }
    }

    /// The stage of the current step that works in a terminal, after that step.
    fn stage_in(&self, task: &Task, terminal: &str) -> Option<(Step, Stage)> {
        let steps = self.steps(task).ok()?;
        let step = step_to_run(&steps, &task.stage)?;
        let stage = stage_of_terminal(&steps, &step, terminal, &self.pinned(&task.id))?;
        Some((step, stage))
    }
}
