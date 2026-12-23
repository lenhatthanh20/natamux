//! `stage-shells.ts`, live part: which agent runs where, and closing the shell of a stage when it
//! ends. Finishing a task and bringing shells back after a restart are in `shells_finish.rs`.

use std::sync::{Arc, OnceLock};

use natamux_agents::launch::agent_of_command;
use natamux_agents::own_programs::agent_of_own_program;
use natamux_core::stages::terminal_lane::{ends_shell1, terminal_of_stage_pinned};
use natamux_proto::events::task_event::TaskEvent;
use natamux_proto::stages::capabilities::can_end_shell;
use natamux_proto::stages::position::{step_index, step_to_run};
use natamux_proto::stages::schema::{Stage, StageKind, Step};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::lane_state;
use natamux_stages::notice_terminal::parent_terminal;
use serde_json::Value;

use crate::agents::lane_report::RESUME_FAILED;
use crate::shared::scheduler::TimerId;
use crate::stages::run::{StageRun, key};
use crate::terminals::limits::SHELL_PROGRAMS;

/// After the launch line is typed, the shell stays in the foreground until the agent is up.
pub const LAUNCH_GRACE_MS: i64 = 30_000;

/// The escape sequences that set the window title, as the Windows console passes them on.
fn exited_marks() -> [String; 2] {
    let title = crate::agents::runner::AGENT_EXITED_TITLE;
    [format!("\x1b]0;{title}"), format!("\x1b]2;{title}")]
}

/// Enough of the last output to find a mark that comes in two pieces.
const MARK_TAIL_CHARS: usize = 64;

pub fn is_shell(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    SHELL_PROGRAMS.contains(&name)
}

impl StageRun {
    /// A stage set to end its shell closes it once its lane is done. This runs before the next
    /// stage starts; a next stage in the same shell closes one that still waits for its agent's
    /// turn end, so it starts a new agent. A finished task is left to `finish`, which keeps the
    /// screens.
    pub fn end_stage_shell(&self, task: &Task, event: &TaskEvent) {
        let Some(stage_id) = event.payload.get("stage").and_then(Value::as_str) else {
            return;
        };
        if task.state.is_finished() {
            return;
        }
        // A planned skip never started the stage, so its shell may hold the agent before it.
        if event.payload.get("planned") == Some(&Value::Bool(true)) {
            return;
        }
        let Ok(steps) = self.steps(task) else {
            return;
        };
        let Some(step) = step_to_run(&steps, stage_id) else {
            return;
        };
        let Some(stage) = step
            .stages()
            .into_iter()
            .find(|each| each.id == stage_id)
            .cloned()
        else {
            return;
        };
        // Still in the step and not done: a stage that waits for approval, or a lane at work.
        let lane_done = task.lanes.get(stage_id).and_then(Value::as_str) == Some("done");
        if task.stage == step.id() && !lane_done {
            return;
        }
        self.close_stage_shell(&task.id, &steps, &stage);
    }

    /// A send back is the end of the stages it leaves, as a pass is. One that goes back inside
    /// the same step leaves none: the stages there run on or run again.
    pub fn end_left_shells(&self, task: &Task) {
        let left = self.state().leaving.get(&task.id).cloned();
        let Some(left) = left.filter(|left| left.id() != task.stage) else {
            return;
        };
        let Ok(steps) = self.steps(task) else {
            return;
        };
        for stage in left.stages() {
            self.close_stage_shell(&task.id, &steps, stage);
        }
    }

    /// Ends the agent or command of a stage set to end its shell, and closes the shell. Shell 1
    /// keeps the task's agent: only another agent that takes over a stage ends the one there, and
    /// starts in the same shell (`picked_agent.rs`). An agent that ended the stage itself, by
    /// `natamux done` or a send back, still runs that command: its shell closes at the turn end.
    /// The shell an open subtask was made from stays open (`kept_terminals`). True when it closes.
    pub(super) fn close_stage_shell(&self, task_id: &str, steps: &[Step], stage: &Stage) -> bool {
        let pinned = self.pinned(task_id);
        if stage.end_shell != Some(true)
            || !can_end_shell(stage)
            || ends_shell1(steps, stage, &pinned)
        {
            return false;
        }
        let command = stage.kind == StageKind::Testing && stage.command.is_some();
        let terminal = if command {
            self.state().command_terminals.remove(task_id)
        } else {
            let terminal = terminal_of_stage_pinned(steps, &stage.id, &pinned);
            let kept = self.kept_terminals(task_id).contains(&terminal);
            (!kept).then_some(terminal)
        };
        let Some(terminal) = terminal else {
            return false;
        };
        if self.state().reported.contains_key(&key(task_id, &terminal)) {
            self.close_at_turn_end(task_id, &terminal);
        } else {
            self.close_shell_now(task_id, &terminal);
        }
        true
    }

    /// The terminals the open subtasks of a task were made from: the agent there waits for their
    /// lines (docs/design-delegation.md, 3.7), so `endShell` keeps them open. Read from the
    /// subtasks' logs each time, so a restart changes nothing.
    pub(super) fn kept_terminals(&self, task_id: &str) -> Vec<String> {
        let tasks = &self.options.tasks;
        let subtasks = tasks.subtasks_of(task_id).unwrap_or_default();
        let mut names: Vec<String> = subtasks
            .into_iter()
            .filter(|subtask| !subtask.state.is_finished())
            .filter_map(|subtask| {
                let events = tasks.list_events(&subtask.id).unwrap_or_default();
                parent_terminal(&events).map(String::from)
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// The last open subtask of a task is gone: each stage shell that is over, set to end its
    /// shell and still open or known to the open shells closes now. Only a kept shell is left in
    /// that state (`close_stage_shell` closes the others when their stage ends). Derived from the
    /// pipeline and the shells, not from the subtasks: a deleted subtask leaves no trace, and a
    /// restart changes nothing. A kept shell that is not open (paused, or waiting after a restart)
    /// is dropped from the open shells, so opening the pane does not bring back the agent of a
    /// stage that is over. A finished task is left to `finish`.
    pub fn close_kept_shells(&self, task_id: &str) {
        let Ok(task) = self.options.tasks.get_task(task_id) else {
            return;
        };
        if task.state.is_finished() {
            return;
        }
        let Ok(steps) = self.steps(&task) else {
            return;
        };
        let Some(current_index) = step_index(&steps, &task.stage) else {
            return;
        };
        let pinned = self.pinned(task_id);
        let current = step_to_run(&steps, &task.stage);
        // Terminals of the lanes at work, also when an over stage shares one (pinned).
        let busy: Vec<String> = current
            .iter()
            .flat_map(|step| {
                step.stages()
                    .into_iter()
                    .filter(|each| lane_state(&task, step, &each.id) != TaskState::Done)
                    .map(|each| terminal_of_stage_pinned(&steps, &each.id, &pinned))
            })
            .collect();
        let kept = self.kept_terminals(task_id);
        // Only steps up to the current one have started.
        let stages = steps[..=current_index]
            .iter()
            .flat_map(|step| step.stages());
        for stage in stages {
            let command = stage.kind == StageKind::Testing && stage.command.is_some();
            if stage.end_shell != Some(true) || command {
                continue;
            }
            let terminal = terminal_of_stage_pinned(&steps, &stage.id, &pinned);
            let closing = self.state().closing.contains_key(&key(task_id, &terminal));
            if closing || busy.contains(&terminal) || kept.contains(&terminal) {
                continue;
            }
            let open = self.options.terminals.is_open(task_id, &terminal);
            if !open && !self.known_shell(task_id, &terminal) {
                continue;
            }
            if self.close_stage_shell(task_id, &steps, stage)
                && !open
                && let Some(open_shells) = &self.options.open_shells
            {
                open_shells.forget_terminal(task_id, &terminal);
            }
        }
    }

    /// The open shells still list this terminal: it waits, comes back or is paused.
    fn known_shell(&self, task_id: &str, terminal: &str) -> bool {
        let Some(open) = &self.options.open_shells else {
            return false;
        };
        let restoring = open.restoring(task_id);
        open.was_running(task_id, terminal)
            || open.is_paused(task_id, terminal)
            || open.waiting(task_id).iter().any(|name| name == terminal)
            || restoring.iter().any(|(name, _)| name == terminal)
    }

    /// A subtask of `parent_id` ended. A parent outside `waiting_for_tasks` can hold a kept
    /// shell too: a group lane is done while another lane still works. The waiting ones are left
    /// to `start_waiting`.
    pub(super) fn close_freed_shells(&self, parent_id: &str) {
        if !self.state().waiting_for_tasks.contains(parent_id) {
            self.close_kept_shells(parent_id);
        }
    }

    /// A deleted task carries no parent id: every open task with a workspace is checked. Deletes
    /// are rare, so the list read is fine.
    pub(super) fn close_all_freed_shells(&self) {
        let tasks = self.options.tasks.list_tasks(None).unwrap_or_default();
        for task in tasks {
            if task.workspace.is_some() && !task.state.is_finished() {
                self.close_freed_shells(&task.id);
            }
        }
    }

    /// The shell waits for the turn end of its agent (`take_report`), or for the grace time when
    /// that never comes.
    fn close_at_turn_end(&self, task_id: &str, terminal: &str) {
        let scheduler = self.options.terminals.scheduler();
        let run = self.weak();
        let (task, name) = (task_id.to_string(), terminal.to_string());
        let own: Arc<OnceLock<TimerId>> = Arc::default();
        let mine = Arc::clone(&own);
        let timer = scheduler.after(self.options.end_shell_grace_ms, move || {
            if let (Some(run), Some(timer)) = (run.upgrade(), mine.get()) {
                run.close_on_timer(&task, &name, *timer);
            }
        });
        let _ = own.set(timer);
        let before = self.state().closing.insert(key(task_id, terminal), timer);
        if let Some(before) = before {
            scheduler.cancel(before);
        }
    }

    /// The grace time is over. A cancel cannot stop a job the scheduler took already, so a timer
    /// of an earlier round closes nothing: the shell of a newer round waits for its own.
    fn close_on_timer(&self, task_id: &str, terminal: &str, timer: TimerId) {
        let shell = key(task_id, terminal);
        let mine = {
            let mut state = self.state();
            let mine = state.closing.get(&shell) == Some(&timer);
            if mine {
                state.closing.remove(&shell);
            }
            mine
        };
        // The agent made a subtask after `natamux done`, in the same turn: its shell stays.
        if mine && !self.kept_terminals(task_id).contains(&terminal.to_string()) {
            self.close_shell_now(task_id, terminal);
        }
    }

    /// Closes now a shell that waits for the turn end of its agent: the turn ended, or a next
    /// stage starts in it.
    pub fn close_pending_shell(&self, task_id: &str, terminal: &str) {
        let timer = self.state().closing.remove(&key(task_id, terminal));
        if let Some(timer) = timer {
            self.options.terminals.scheduler().cancel(timer);
            self.close_shell_now(task_id, terminal);
        }
    }

    /// The task's shells that wait for the turn end of their agent to close. A pane grid leaves
    /// them out, so a new stage terminal is not drawn in their place first and then resized.
    pub fn closing_shells(&self, task_id: &str) -> Vec<String> {
        let prefix = key(task_id, "");
        self.state()
            .closing
            .keys()
            .filter_map(|shell| shell.strip_prefix(&prefix))
            .map(str::to_string)
            .collect()
    }

    pub(super) fn close_shell_now(&self, task_id: &str, terminal: &str) {
        self.options.terminals.close_one(task_id, terminal);
        self.forget_shell(task_id, terminal);
    }

    /// What the runner knows of a shell the daemon ended: the next agent there is a new one.
    pub fn forget_shell(&self, task_id: &str, terminal: &str) {
        // The killed agent never ends its turn, so its report would swallow the first turn end
        // of the next agent in this shell.
        let shell = key(task_id, terminal);
        let mut state = self.state();
        state.reported.remove(&shell);
        state.launched.remove(&shell);
        state.output_tails.remove(&shell);
    }

    /// The output of a shell showed that its agent failed and is gone (`GenericSignals`). Its
    /// launch no longer counts, so a retry starts a new agent at once, not after the grace time.
    pub(super) fn forget_failed_agent(&self, task_id: &str, event: &TaskEvent) {
        let terminal = event.payload.get("terminal").and_then(Value::as_str);
        if ["agent.failed", RESUME_FAILED].contains(&event.kind.as_str())
            && event.source == "system"
            && let Some(terminal) = terminal
        {
            self.forget_shell(task_id, terminal);
        }
    }

    /// A prompt goes into a running agent only. Pasted into a shell, its lines would run as
    /// commands. An agent this daemon started runs while the program in the foreground is not a
    /// shell, and for a short time after its start, until its first hook. In any other shell a
    /// program in the foreground counts only when it is a known agent: `sleep` or a dev server is
    /// none. Windows names no foreground program, so there a known agent under the shell counts.
    /// Reads the shared process list, at most 2 s old: this runs for every poll of the terminal
    /// list.
    pub fn agent_runs(&self, task_id: &str, terminal: &str) -> bool {
        self.agent_runs_in(task_id, terminal, false)
    }

    /// As `agent_runs`, with a `ps` that starts now when the shared list shows no agent: an agent
    /// a person just started counts. Only for a one-off act of a person, never on a timer.
    pub fn agent_runs_now(&self, task_id: &str, terminal: &str) -> bool {
        self.agent_runs_in(task_id, terminal, false) || self.agent_runs_in(task_id, terminal, true)
    }

    /// Whether an agent must end in the shell before another one starts there: as
    /// `agent_runs_now`, or one that only the processes show. A shell in front can be the script of
    /// an agent. That is no reason to paste into it, but a launch line must not go to it.
    pub(super) fn agent_to_end(&self, task_id: &str, terminal: &str) -> bool {
        let shown = || {
            let commands = self.options.terminals.commands_now(task_id, terminal);
            self.agent_of_commands(task_id, commands.as_deref())
        };
        self.agent_runs_now(task_id, terminal) || shown().is_some()
    }

    /// An agent that `agent_runs` misses, as a shell script is one with only a shell in front.
    pub(super) fn script_agent_in(&self, task_id: &str, terminal: &str) -> bool {
        !self.agent_runs(task_id, terminal) && self.agent_to_end(task_id, terminal)
    }

    fn agent_runs_in(&self, task_id: &str, terminal: &str, fresh: bool) -> bool {
        let shell = key(task_id, terminal);
        if !self.options.terminals.is_open(task_id, terminal) {
            // A new shell with this name has no agent in it.
            let mut state = self.state();
            state.launched.remove(&shell);
            state.output_tails.remove(&shell);
            return false;
        }
        let launched = self
            .state()
            .launched
            .get(&shell)
            .map(|launched| (launched.at, launched.reported));
        let program = self.options.terminals.foreground(task_id, terminal);
        let busy = program.as_deref().is_some_and(|program| !is_shell(program));
        let Some((at, reported)) = launched else {
            if busy {
                return self.known_agent_runs(task_id, terminal, fresh);
            }
            // Gated on Windows: a failed foreground read elsewhere keeps its answer.
            return self.options.windows
                && program.is_none()
                && self.agent_in(task_id, terminal).is_some();
        };
        if busy {
            return true;
        }
        // Some platforms name only the shell (Windows does), so an agent started here counts.
        // The grace time is for an agent that still starts: one that reported already and left
        // the foreground has ended, and a prompt pasted now would run as a command.
        program.is_none()
            || self.options.windows
            || (!reported && self.now() - at < LAUNCH_GRACE_MS)
    }

    /// Whether the processes of a shell show a known agent. Where they cannot be listed at all,
    /// the program in the foreground gets the benefit of the doubt.
    fn known_agent_runs(&self, task_id: &str, terminal: &str, fresh: bool) -> bool {
        let terminals = &self.options.terminals;
        let commands = if fresh {
            terminals.commands_now(task_id, terminal)
        } else {
            terminals.commands(task_id, terminal)
        };
        let agent = self.agent_of_commands(task_id, commands.as_deref());
        commands.is_none() || agent.is_some()
    }

    /// The agent that runs in a terminal, for its pane header: the one its processes show.
    /// Where the platform does not list them, or just after the launch, the one this daemon
    /// started there. None for a program that is no agent Natamux knows. May run `ps`.
    pub fn agent_in(&self, task_id: &str, terminal: &str) -> Option<String> {
        let commands = self.options.terminals.commands(task_id, terminal);
        if let Some(agent) = self.agent_of_commands(task_id, commands.as_deref()) {
            return Some(agent);
        }
        let launched = self
            .state()
            .launched
            .get(&key(task_id, terminal))
            .cloned()?;
        (commands.is_none() || self.now() - launched.at < LAUNCH_GRACE_MS).then_some(launched.agent)
    }

    /// The agent that the processes of a shell show: a known one, or a program that the project
    /// lists in `agents.programs`.
    pub fn agent_of_commands(&self, task_id: &str, commands: Option<&[String]>) -> Option<String> {
        let commands = commands.filter(|lines| !lines.is_empty())?;
        let program_of = |agent: &str| self.options.agents.program_of(agent);
        let mut lines = commands.iter();
        if let Some(agent) = lines.find_map(|line| agent_of_command(line, program_of)) {
            return Some(agent.to_string());
        }
        let programs = self.settings(&self.task(task_id).ok()?).agents.programs;
        let mut lines = commands.iter();
        let own = lines.find_map(|line| agent_of_own_program(line, &programs));
        own.map(str::to_string)
    }

    /// Output of a terminal of a task. A held first prompt waits for it (see `pasted_prompt`).
    /// On Windows an agent started here counts as running until its launch line sets the window
    /// title that says it has ended (/exit, a crash). Nothing else runs on the output path.
    pub fn on_output(&self, task_id: &str, terminal: &str, data: &[u8]) {
        self.options.agents.on_output(task_id, terminal, data);
        self.read_setup(task_id, terminal, data);
        if !self.options.windows {
            return;
        }
        let shell = key(task_id, terminal);
        let mut state = self.state();
        if !state.launched.contains_key(&shell) {
            return;
        }
        let tail = state.output_tails.get(&shell).cloned().unwrap_or_default();
        let text = tail + &String::from_utf8_lossy(data);
        if exited_marks()
            .iter()
            .any(|mark| text.contains(mark.as_str()))
        {
            state.launched.remove(&shell);
            state.output_tails.remove(&shell);
            return;
        }
        let start = text
            .char_indices()
            .rev()
            .nth(MARK_TAIL_CHARS - 1)
            .map_or(0, |(index, _)| index);
        state.output_tails.insert(shell, text[start..].to_string());
    }
}
