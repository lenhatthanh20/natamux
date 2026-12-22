//! `stage-launcher.ts`, the starts that are not a stage's first: a resume, the agents that come
//! back when the daemon starts, and an agent started by a person.

use natamux_agents::custom::{agent_kind, has_adapter};
use natamux_agents::launch::LAST_SESSION;
use natamux_core::stages::terminal_lane::{stage_agent, terminal_of_stage_pinned};
use natamux_core::tasks::dependencies::waiting_on;
use natamux_proto::events::task_event::TaskEvent;
use natamux_proto::stages::position::find_step;
use natamux_proto::stages::schema::{Stage, StageKind, Step};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::{KEEPS_TURN, RESUMED_STATES, lane_state, run_by_agent};
use natamux_stages::ci::stages_waiting_for_ci;
use serde_json::{Value, json};

use crate::agents::lane_report::{NOT_RESTORED, RESUME_FAILED, report_lane};
use crate::agents::runner::OwnAgent;
use crate::stages::errors::{StageResult, action};
use crate::stages::launcher::GO_ON_PROMPT;
use crate::stages::picked_agent::{OTHER_AGENT_NOTE, Pick, own_for};
use crate::stages::run::StageRun;
use crate::terminals::limits::MAIN_TERMINAL;

impl StageRun {
    /// A person resumed a stage that waited for them. Its agent may be gone, for example after a
    /// restart, and then starts again. One that still runs and ended its turn waits at its
    /// prompt, so it is asked to go on. One that asked gets nothing: the Enter would answer its
    /// menu.
    pub fn resume_stage(&self, task_id: &str, event: &TaskEvent) {
        if let Err(error) = self.resume_stage_once(task_id, event) {
            eprintln!("Could not resume the stage of {task_id}: {error}");
        }
    }

    fn resume_stage_once(&self, task_id: &str, event: &TaskEvent) -> StageResult<()> {
        let task = self.task(task_id)?;
        let step = self.step_of(&task)?;
        let wanted = event.payload.get("stage").and_then(Value::as_str);
        let Some(stage) = step
            .stages()
            .into_iter()
            .find(|candidate| Some(candidate.id.as_str()) == wanted)
            .cloned()
        else {
            return Ok(());
        };
        let terminal = self.terminal_of(&task, &stage.id)?;
        if let Some(agent) = event.payload.get("agent").and_then(Value::as_str) {
            self.end_other_agent(&task.id, &terminal, agent);
        }
        if !self.agent_runs(&task.id, &terminal) {
            self.relaunch(&task, &stage, None, false, false)?;
        } else if self.ended_turn(&task.id, &stage.id) {
            self.options
                .terminals
                .paste(&task.id, GO_ON_PROMPT, &terminal)?;
        }
        Ok(())
    }

    /// True when the last thing the stage's agent did was to end its turn. Only the agent's own
    /// events count: a CI result, an edit, a restart's launch or this resume leave it there.
    fn ended_turn(&self, task_id: &str, stage_id: &str) -> bool {
        for stored in self.events(task_id).iter().rev() {
            let event = &stored.event;
            let stage = event.payload.get("stage").and_then(Value::as_str);
            let other_stage = stage.is_some_and(|stage| stage != stage_id);
            if !stored.accepted
                || other_stage
                || event.source != "agent"
                || KEEPS_TURN.contains(&event.kind.as_str())
            {
                continue;
            }
            // After an API error the agent waits at its prompt, as after a turn end.
            return event.kind == "agent.finished" || event.kind == "agent.failed";
        }
        false
    }

    /// Agents end with the daemon. At its start, each stage an agent worked on gets its agent
    /// back, and the task keeps its state. A stage in review gets it too, so you can ask it for
    /// changes.
    pub fn resume_agents(&self) {
        let all = self.all_tasks();
        for task in &all {
            if task.state.is_finished() {
                continue;
            }
            self.setup_cut_off(task);
            // A stage the settings no longer have: the task waits for a person, the daemon starts.
            let Ok(step) = self.step_of(task) else {
                continue;
            };
            for stage in step.stages() {
                if let Err(error) = self.resume_lane(task, &step, stage, &all) {
                    let reason = error.to_string();
                    let message = format!(
                        "After a restart, the agent of the {} stage did not come back: {reason}",
                        stage.id
                    );
                    self.not_back(task, stage, RESUME_FAILED, &reason, &message);
                }
            }
        }
        if let Some(open) = &self.options.open_shells {
            open.release_held();
        }
    }

    /// A lane whose agent is not back after a restart. It must not look at work with nobody there.
    fn not_back(&self, task: &Task, stage: &Stage, kind: &str, reason: &str, message: &str) {
        let terminal = self
            .terminal_of(task, &stage.id)
            .unwrap_or_else(|_| MAIN_TERMINAL.into());
        let lane = (stage.id.as_str(), terminal.as_str());
        let facts = json!({ "reason": reason });
        report_lane(&self.options.tasks, &task.id, lane, kind, facts, message);
        self.options.bus.deliver_all();
    }

    fn resume_lane(
        &self,
        task: &Task,
        step: &Step,
        stage: &Stage,
        all: &[Task],
    ) -> StageResult<()> {
        let state = lane_state(task, step, &stage.id);
        // A stage that waited for its workspace or for other tasks waits again: the restart
        // emptied those lists. Checked in the order start_agent and start_command check.
        if state == TaskState::Ready
            && (stage.kind == StageKind::Testing || self.has_agent(task, stage))
        {
            self.wait_again(task, stage, all);
            return Ok(());
        }
        // The restart killed the shell of a test command, so its result never comes. It runs
        // again. A stage that waits for CI is resume_ci_checks' work.
        if stage.kind == StageKind::Testing
            && stage.command.is_some()
            && state == TaskState::Running
            && !stages_waiting_for_ci(&self.events(&task.id)).contains(&stage.id)
        {
            return self.run_command_again(task, stage);
        }
        let working = RESUMED_STATES.contains(&state);
        let terminal = self.terminal_of(task, &stage.id)?;
        // No agent Natamux started for it, or a task left to a person: a person runs their own
        // in the shell.
        let agent = if task.without_agent == Some(true) {
            None
        } else {
            self.picked_agent(&task.id, &stage.id, &terminal)
                .or_else(|| stage_agent(stage).agent)
                .or_else(|| task.agent.clone())
        };
        // An agent the person quit before the app closed stays quit; the stage can be resumed.
        // A paused agent waits until someone opens its task.
        let stays = self.options.open_shells.as_ref().is_some_and(|open| {
            !open.was_running(&task.id, &terminal) || open.is_paused(&task.id, &terminal)
        });
        let Some(agent) = agent.filter(|_| working && !stays) else {
            return Ok(());
        };
        if has_adapter(&agent) {
            // In a group, the newest session of the folder may be the other stage's.
            return self.relaunch(task, stage, None, !step.is_group(), true);
        }
        // Another CLI (no hooks, no sessions) is not started again.
        let at_work = matches!(state, TaskState::Running | TaskState::Idle);
        if at_work && run_by_agent(stage) && task.workspace.is_some() {
            let message = format!(
                "Natamux cannot start {agent} again after a restart. Start it in Terminal \
                 {terminal}, or go on with another agent"
            );
            self.not_back(task, stage, NOT_RESTORED, "no adapter", &message);
        }
        Ok(())
    }

    fn wait_again(&self, task: &Task, stage: &Stage, all: &[Task]) {
        if task.workspace.is_none() {
            self.state().waiting_for_workspace.insert(task.id.clone());
            return;
        }
        let blockers = self.options.tasks.blockers(task).unwrap_or_default();
        let waits = !waiting_on(task, all).is_empty() || self.waits_for_subtasks(task, &blockers);
        if !self.has_agent(task, stage) {
            return;
        }
        if waits {
            self.state().waiting_for_tasks.insert(task.id.clone());
        } else if self.slot_wait(&task.id, &stage.id).is_some()
            || (run_by_agent(stage) && self.needs_work(task, &blockers.done_subtasks))
        {
            // It waited for a slot, or the stop came during the merge: nobody else starts it.
            self.start_in_background(&task.id, &[TaskState::Ready], None);
        }
    }

    fn run_command_again(&self, task: &Task, stage: &Stage) -> StageResult<()> {
        let stopped = self.apply_system(&task.id, "agent.stopped", json!({ "stage": stage.id }))?;
        if stopped.accepted {
            let (task_id, stage) = (task.id.clone(), stage.clone());
            self.background(move |run| {
                if let Err(error) = run.start_stage(&task_id, &stage, None) {
                    eprintln!("Could not run the command of {task_id} again: {error}");
                }
            });
        }
        Ok(())
    }

    /// Starts the agent of a stage again when it is gone. It goes on with the last session it
    /// reported in its shell, else with its session of the stage; Claude Code with `newest` also
    /// with the newest of the folder. With none, it gets the stage prompt again. An agent a person
    /// picked, just now (`picked`) or for this round, goes before the stage's own and the task's.
    /// At the daemon's start (`restart`) its pane shows a spinner until the agent runs.
    fn relaunch(
        &self,
        task: &Task,
        stage: &Stage,
        picked: Option<&str>,
        newest: bool,
        restart: bool,
    ) -> StageResult<()> {
        if !run_by_agent(stage) || task.workspace.is_none() {
            return Ok(());
        }
        let terminal = self.terminal_of(task, &stage.id)?;
        if self.agent_runs(&task.id, &terminal) {
            return Ok(());
        }
        let picked = picked
            .map(String::from)
            .or_else(|| self.picked_agent(&task.id, &stage.id, &terminal));
        if !restart && self.start_after_question(task, stage, picked.as_deref())? {
            return Ok(());
        }
        let agent = picked
            .or_else(|| stage_agent(stage).agent)
            .or_else(|| Some(self.picked_before_setup(&task.id, &stage.id)?.1))
            .or_else(|| task.agent.clone())
            .unwrap_or_else(|| "claude-code".into());
        let own = own_for(task, stage, self.step_of(task)?.is_group(), &agent);
        let claude = agent_kind(&agent) == "claude-code";
        let session = self
            .options
            .open_shells
            .as_ref()
            .and_then(|open| open.session_of(&task.id, &terminal, &agent))
            .or_else(|| self.last_session(task, &stage.id, &agent, &terminal))
            .or_else(|| (newest && claude).then(|| LAST_SESSION.to_string()));
        let text = match session {
            None => {
                let prompt = (self.prompt_of(task, stage, None))(&agent).text;
                let prompt = self.work_told_before(task, stage).add_note(prompt);
                let before = self.last_launched(&task.id, &terminal);
                if before.is_some_and(|before| before != agent) {
                    format!("{prompt}\n\n{OTHER_AGENT_NOTE}")
                } else {
                    prompt
                }
            }
            Some(_) => String::new(),
        };
        let launched = self.try_launch(
            &task.id,
            &stage.id,
            &agent,
            &terminal,
            &text,
            session.as_deref(),
            &own,
        );
        match launched {
            // `resume_agents` tells it: no check failed.
            Err(reason) if restart => return Err(action(reason)),
            Err(reason) => return self.fail_stage(&task.id, &stage.id, &reason),
            Ok(()) => {}
        }
        if restart && let Some(open) = &self.options.open_shells {
            open.mark_starting(&task.id, &terminal, &agent);
        }
        Ok(())
    }

    /// The last session that the agent reported from this stage. A hook event does not name its
    /// agent, so the session is this agent's only when the launch before it in this shell is.
    pub fn last_session(
        &self,
        task: &Task,
        stage_id: &str,
        agent: &str,
        terminal: &str,
    ) -> Option<String> {
        let steps = self.steps(task).ok()?;
        let pinned = self.pinned(&task.id);
        let shell_of =
            |id: &str| find_step(&steps, id).map(|_| terminal_of_stage_pinned(&steps, id, &pinned));
        let mut found: Option<String> = None;
        for stored in self.events(&task.id).iter().rev() {
            let event = &stored.event;
            // A session from before another agent was started in this shell is not this agent's,
            // and neither is one that another agent reported after its start (T-0515 M579).
            // The own agent of a stage in another shell does not count.
            let launch_stage = event.payload.get("stage").and_then(Value::as_str);
            let launch_shell = event.payload.get("terminal").and_then(Value::as_str);
            let other_shell = launch_stage.is_some_and(|stage| {
                stage != stage_id && shell_of(stage).as_deref() != Some(terminal)
            }) || launch_shell.is_some_and(|shell| shell != terminal);
            let other_agent = event.payload.get("agent").and_then(Value::as_str) != Some(agent);
            if event.kind == "agent.launched" && !other_shell {
                if other_agent {
                    return None;
                }
                if found.is_some() {
                    return found;
                }
            }
            let session = event.payload.get("sessionId").and_then(Value::as_str);
            let from_stage = event.source == "agent" && launch_stage == Some(stage_id);
            if let (true, None, Some(session)) = (from_stage, &found, session)
                && !session.is_empty()
            {
                found = Some(session.into());
            }
        }
        // A log with no launch keeps the session.
        found
    }

    /// An agent started by a person: Start agent in the dashboard or the CLI. A stage that waits
    /// for its agent starts it, with the stage prompt; one whose agent is gone gets it back. An
    /// agent that runs already gets no second one beside it: the prompt of a stage that waits, or
    /// the prompt given, goes to it instead. Another agent picked for a stage that stopped takes
    /// its place. A task with no workspace gets one from `make_workspace` first.
    pub fn start_by_hand<'a>(
        &self,
        task_id: &str,
        pick: impl Into<Pick<'a>>,
        prompt: Option<&str>,
        make_workspace: Option<&dyn Fn() -> StageResult<()>>,
    ) -> StageResult<Task> {
        let pick = pick.into();
        self.options.tasks.set_without_agent(task_id, false)?;
        let mut made = false;
        if let Some(make) = make_workspace
            && self.task(task_id)?.workspace.is_none()
        {
            // The new workspace starts the stage that waits for it. It must start the agent
            // picked here, not the task's own.
            self.start_in_new_workspace(task_id, pick, make)?;
            made = true;
        }
        // A new workspace may be starting the stage right now.
        self.wait_for_start(task_id);
        // The setup script of the new worktree goes before the agent of a subtask.
        if self.hold_start(task_id, pick, prompt, made)? {
            return self.task(task_id);
        }
        self.start_picked(task_id, pick, prompt)
    }

    pub(super) fn start_picked(
        &self,
        task_id: &str,
        pick: Pick<'_>,
        prompt: Option<&str>,
    ) -> StageResult<Task> {
        if prompt.is_none() && self.go_on_by_hand(task_id, pick)? {
            return self.task(task_id);
        }
        self.forget_slot_wait(task_id);
        if prompt.is_none() {
            let finished = self.task(task_id)?.state.is_finished();
            self.start_lanes_with(task_id, pick)?;
            let task = self.task(task_id)?;
            // A branch with no path to take ended the task: no agent is left to start. A stage
            // that waits for a slot starts its agent by itself.
            if (!finished && task.state.is_finished()) || self.waits_for_slot(task_id) {
                return Ok(task);
            }
        }
        let agent = self.agent_to_start(task_id, pick)?;
        self.prompt_or_start(task_id, &agent, prompt)
    }

    fn start_in_new_workspace(
        &self,
        task_id: &str,
        pick: Pick<'_>,
        make_workspace: &dyn Fn() -> StageResult<()>,
    ) -> StageResult<()> {
        let chosen = self.choose(task_id, pick)?;
        let made = make_workspace();
        if made.is_ok() {
            self.wait_for_start(task_id);
        }
        self.state().chosen_agents.remove(&chosen);
        made
    }

    /// The stages that wait for an agent, or whose agent is gone, start the one a person picked.
    pub(super) fn start_lanes_with(&self, task_id: &str, pick: Pick<'_>) -> StageResult<()> {
        let chosen = self.choose(task_id, pick)?;
        let before = self.state().start_work.get(task_id).cloned();
        // First the stages at work: one that fails to start now is not tried twice.
        let waiting = [TaskState::Draft, TaskState::Ready];
        let started = self
            .relaunch_lanes(task_id, pick)
            .and_then(|()| self.start_lanes(task_id, &waiting, None));
        // A stage that ends at once, as a context of the task's own text does, starts the next
        // one on its own thread. That one launches the picked agent: a second launch of the
        // shell at the same time fails on the launch script.
        self.wait_for_new_start(task_id, before.as_ref());
        self.state().chosen_agents.remove(&chosen);
        started
    }

    fn relaunch_lanes(&self, task_id: &str, pick: Pick<'_>) -> StageResult<()> {
        let task = self.task(task_id)?;
        let step = self.step_of(&task)?;
        for stage in step.stages() {
            if RESUMED_STATES.contains(&lane_state(&task, &step, &stage.id)) {
                self.relaunch(&task, stage, pick.agent_for(&stage.id), false, false)?;
            }
        }
        Ok(())
    }

    /// The terminal of a stage at work whose agent runs. A stage can have a shell of its own, so
    /// Shell 1 alone does not tell whether the task has an agent.
    fn lane_with_agent(&self, task_id: &str) -> StageResult<Option<String>> {
        let task = self.task(task_id)?;
        let step = self.step_of(&task)?;
        for stage in step.stages() {
            let state = lane_state(&task, &step, &stage.id);
            if !run_by_agent(stage) || !RESUMED_STATES.contains(&state) {
                continue;
            }
            let terminal = self.terminal_of(&task, &stage.id)?;
            if self.agent_runs(task_id, &terminal) {
                return Ok(Some(terminal));
            }
        }
        Ok(None)
    }

    /// The prompt goes to the agent that runs. With none, the picked agent starts in Shell 1.
    fn prompt_or_start(
        &self,
        task_id: &str,
        agent: &str,
        prompt: Option<&str>,
    ) -> StageResult<Task> {
        let running = if self.agent_runs(task_id, MAIN_TERMINAL) {
            Some(MAIN_TERMINAL.to_string())
        } else {
            // A task at an unknown stage has no lane, and still takes a prompt.
            self.lane_with_agent(task_id).unwrap_or_default()
        };
        if let Some(terminal) = running {
            if let Some(prompt) = prompt {
                self.options.terminals.paste(task_id, prompt, &terminal)?;
            }
            return self.task(task_id);
        }
        let task =
            self.options
                .agents
                .start(task_id, agent, prompt, None, None, &OwnAgent::default())?;
        self.note_launch(task_id, MAIN_TERMINAL, agent);
        Ok(task)
    }
}
