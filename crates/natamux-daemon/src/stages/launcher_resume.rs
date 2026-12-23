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
use natamux_stages::actions::{RESUMED_STATES, lane_state, run_by_agent};
use natamux_stages::ci::stages_waiting_for_ci;
use serde_json::{Value, json};

use crate::agents::lane_report::{NOT_RESTORED, RESUME_FAILED, report_lane};
use crate::agents::parent_verbs::check_can_start;
use crate::stages::cut_turns::last_act;
use crate::stages::errors::{StageResult, action};
use crate::stages::launcher::GO_ON_PROMPT;
use crate::stages::picked_agent::{OTHER_AGENT_NOTE, Pick, own_for};
use crate::stages::run::StageRun;
use crate::stages::start_prompt::Started;
use crate::terminals::limits::MAIN_TERMINAL;

impl StageRun {
    /// A person resumed a stage that waited for them. Its agent may be gone, for example after a
    /// restart, and then starts again. One that still runs and ended its turn, or whose turn a
    /// restart cut, waits at its prompt, so it is asked to go on. One that asked gets nothing: the
    /// Enter would answer its menu.
    pub fn resume_stage(&self, task_id: &str, event: &TaskEvent) {
        if let Err(error) = self.resume_stage_once(task_id, event) {
            eprintln!("Could not resume the stage of {task_id}: {error}");
        }
    }

    fn resume_stage_once(&self, task_id: &str, event: &TaskEvent) -> StageResult<()> {
        let clicked_at = self.options.terminals.scheduler().now();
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
        let owed = self.owed_text(&task.id, &stage.id, &terminal);
        let go_on = owed.is_none();
        let text = owed.or_else(|| self.cut_prompt(&task.id, &stage.id).map(String::from));
        let picked = event.payload.get("agent").and_then(Value::as_str);
        let ended = picked.is_some_and(|agent| self.end_for_pick(&task.id, &terminal, agent))
            || self.end_script_agent(&task.id, &terminal);
        let planned = self.end_for_plan(&task.id, &terminal, event);
        let at_limit = self.end_at_limit(&task.id, &terminal);
        if !self.agent_runs(&task.id, &terminal) {
            // The session of the picked agent does not know what the ended one did.
            let more = ended.then_some(OTHER_AGENT_NOTE);
            let more = more.or((planned || at_limit).then_some(GO_ON_PROMPT));
            let text = text.or(more.map(String::from)).unwrap_or_default();
            self.relaunch(&task, &stage, None, false, false, &text)?;
            return Ok(());
        }
        let ended_turn = || self.ended_turn(&task.id, &stage.id);
        let text = text.or_else(|| ended_turn().then(|| GO_ON_PROMPT.to_string()));
        if let Some(text) = text {
            let how = (go_on, clicked_at);
            self.type_to_agent(&task.id, &stage.id, &terminal, &text, how)?;
        }
        Ok(())
    }

    /// True when the last thing the stage's agent did was to end its turn. After an API error the
    /// agent waits at its prompt too.
    pub(super) fn ended_turn(&self, task_id: &str, stage_id: &str) -> bool {
        last_act(&self.events(task_id), stage_id)
            .is_some_and(|event| event.kind == "agent.finished" || event.kind == "agent.failed")
    }

    /// Agents end with the daemon. At its start, each stage an agent worked on gets its agent
    /// back, and the task keeps its state, except a stage whose turn was cut: it waits for you. A
    /// stage in review gets its agent too, so you can ask it for changes.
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
                    let facts = json!({ "reason": reason });
                    self.tell_lane(task, stage, RESUME_FAILED, facts, &message);
                }
            }
        }
        if let Some(open) = &self.options.open_shells {
            open.release_held();
        }
    }

    /// A lane whose agent does not work after a restart: it is not back, or waits at its prompt.
    /// The lane must not look at work.
    pub(super) fn tell_lane(
        &self,
        task: &Task,
        stage: &Stage,
        kind: &str,
        facts: Value,
        message: &str,
    ) {
        let terminal = self
            .terminal_of(task, &stage.id)
            .unwrap_or_else(|_| MAIN_TERMINAL.into());
        let lane = (stage.id.as_str(), terminal.as_str());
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
            if self.relaunch(task, stage, None, !step.is_group(), true, "")? {
                self.tell_cut(task, step, stage);
            }
            return Ok(());
        }
        // Another CLI (no hooks, no sessions) is not started again.
        let at_work = matches!(state, TaskState::Running | TaskState::Idle);
        if at_work && run_by_agent(stage) && task.workspace.is_some() {
            let message = format!(
                "Natamux cannot start {agent} again after a restart. Start it in Terminal \
                 {terminal}, or go on with another agent"
            );
            let facts = json!({ "reason": "no adapter" });
            self.tell_lane(task, stage, NOT_RESTORED, facts, &message);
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
    /// with the newest of the folder. On a session it gets `go_on` as its prompt, if any. With no
    /// session, it gets the stage prompt again. An agent a person picked, just now (`picked`) or
    /// for this round, goes before the stage's own and the task's. At the daemon's start
    /// (`restart`) its pane shows a spinner until the agent runs. True when it was started on a
    /// session.
    pub(super) fn relaunch(
        &self,
        task: &Task,
        stage: &Stage,
        picked: Option<&str>,
        newest: bool,
        restart: bool,
        go_on: &str,
    ) -> StageResult<bool> {
        if !run_by_agent(stage) || task.workspace.is_none() {
            return Ok(false);
        }
        let terminal = self.terminal_of(task, &stage.id)?;
        if self.agent_runs(&task.id, &terminal) {
            return Ok(false);
        }
        let picked = picked
            .map(String::from)
            .or_else(|| self.picked_agent(&task.id, &stage.id, &terminal));
        if !restart && self.start_after_question(task, stage, picked.as_deref())? {
            return Ok(false);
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
            Some(_) => go_on.to_string(),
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
            Err(reason) => {
                self.fail_stage(&task.id, &stage.id, &reason)?;
                return Ok(false);
            }
            Ok(()) => {}
        }
        if restart && let Some(open) = &self.options.open_shells {
            open.mark_starting(&task.id, &terminal, &agent);
        }
        Ok(session.is_some())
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
        // An agent that a person started by hand there has no launch, only its hooks.
        let by_hand = self.options.open_shells.as_ref().and_then(|open| {
            let there = open.agent_of(&task.id, terminal)?;
            let session = open.session_of(&task.id, terminal, &there);
            session.filter(|_| agent_kind(&there) != agent_kind(agent))
        });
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
                && by_hand.as_deref() != Some(session)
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
    /// the prompt given, goes to it instead (`prompt_or_start`). Another agent picked for a stage
    /// that stopped takes its place. A task with no workspace gets one from `make_workspace` first.
    pub fn start_by_hand<'a>(
        &self,
        task_id: &str,
        pick: impl Into<Pick<'a>>,
        prompt: Option<&str>,
        make_workspace: Option<&dyn Fn() -> StageResult<()>>,
    ) -> StageResult<Task> {
        let started = self.start_by(task_id, pick, prompt, make_workspace, None)?;
        Ok(started.task)
    }

    /// As `start_by_hand`, also for a start that the agent of a task (`by`) asks for: its prompt
    /// never reads as the owner's.
    pub fn start_by<'a>(
        &self,
        task_id: &str,
        pick: impl Into<Pick<'a>>,
        prompt: Option<&str>,
        make_workspace: Option<&dyn Fn() -> StageResult<()>>,
        by: Option<&str>,
    ) -> StageResult<Started> {
        let pick = pick.into();
        if by.is_some() {
            check_can_start(&self.task(task_id)?)?;
        }
        self.refuse_in_removal(task_id)?;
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
        let started = if self.hold_start(task_id, pick, prompt, made, by)? {
            self.started(task_id, false)?
        } else {
            self.start_picked(task_id, pick, prompt, by)?
        };
        let new_agent = made || started.new_agent;
        Ok(Started {
            new_agent,
            ..started
        })
    }

    pub(super) fn start_picked(
        &self,
        task_id: &str,
        pick: Pick<'_>,
        prompt: Option<&str>,
        by: Option<&str>,
    ) -> StageResult<Started> {
        // First: a failed stage goes on now, whatever its start waited for before.
        self.forget_slot_wait(task_id);
        if let Some(prompt) = prompt
            && let Some(started) = self.take_over_with(task_id, pick, prompt, by)?
        {
            return Ok(started);
        }
        if prompt.is_none() && self.go_on_by_hand(task_id, pick)? {
            return self.started(task_id, false);
        }
        if prompt.is_none() {
            let finished = self.task(task_id)?.state.is_finished();
            self.start_lanes_with(task_id, pick)?;
            let task = self.task(task_id)?;
            // A branch with no path to take ended the task: no agent is left to start. A stage
            // that waits for a slot starts its agent by itself.
            if (!finished && task.state.is_finished()) || self.waits_for_slot(task_id) {
                return self.started(task_id, false);
            }
        }
        let agent = self.agent_to_start(task_id, pick)?;
        self.prompt_or_start(task_id, &agent, prompt, by)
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
                let picked = pick.agent_for(&stage.id);
                self.relaunch(&task, stage, picked, false, false, "")?;
            }
        }
        Ok(())
    }
}
