//! What a stage types to its agent that runs: its prompt, the result of its checks, the go-on text
//! of a resume. `TerminalService::typing_hold` decides when. A text that must wait is tried again,
//! and when nothing frees the terminal in time the stage asks the owner, who gets it typed with
//! Resume.

use natamux_proto::events::task_event::{StoredEvent, TaskEvent};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::lane_state;
use serde_json::{Value, json};

use crate::agents::lane_report::PROMPT_NOT_SENT;
use crate::stages::cut_turns::of_other_stage;
use crate::stages::errors::{StageError, StageResult, action};
use crate::stages::run::{StageRun, key};
use crate::stages::runner::payload_text;
use crate::terminals::service_typing::{HOLD_MS, Hold};
use crate::terminals::types::Menu;

/// How long unsent text or a menu holds a text before the owner is asked.
const PATIENCE_MS: u64 = 60_000;

/// The field of `agent.asked` that keeps the text.
const UNSENT_TEXT: &str = "unsentPrompt";

/// A text that waits for the terminal of its stage.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Line {
    stage: String,
    text: String,
    /// The agent only needs a push: a line that the owner sends it does instead.
    go_on: bool,
    /// The act that asks for the text, on the terminals' clock.
    asked_at: u64,
    /// When the owner is asked, on the same clock.
    tell_at: u64,
    /// The start of the stage that the text is about, by its place in the log.
    round: i64,
}

impl StageRun {
    /// As `TerminalService::typing_hold`. An agent whose hook came in is up, however new its shell.
    pub fn typing_hold(&self, task_id: &str, terminal: &str) -> Option<Hold> {
        let hold = self.options.terminals.typing_hold(task_id, terminal)?;
        let loading = matches!(hold, Hold::Loading { .. });
        let reported = || {
            let state = self.state();
            let launched = state.launched.get(&key(task_id, terminal));
            launched.is_some_and(|launched| launched.reported)
        };
        let up = loading && (!self.options.agents_load || reported());
        (!up).then_some(hold)
    }

    /// Types `text` to the agent of a stage, now or once its terminal is free. `asked_at` is the
    /// time of the act that asks for it, on the terminals' clock.
    pub(super) fn type_to_agent(
        &self,
        task_id: &str,
        stage_id: &str,
        terminal: &str,
        text: &str,
        (go_on, asked_at): (bool, u64),
    ) -> StageResult<()> {
        let shell = key(task_id, terminal);
        // The newer text takes the place of one that still waits.
        self.state().held_lines.remove(&shell);
        let Some(hold) = self.typing_hold(task_id, terminal) else {
            self.options.terminals.paste(task_id, text, terminal)?;
            return Ok(());
        };
        let now = self.options.terminals.scheduler().now();
        let line = Line {
            stage: stage_id.into(),
            text: text.into(),
            go_on,
            asked_at,
            tell_at: now.saturating_add(PATIENCE_MS),
            round: self.last_start(task_id, stage_id).seq,
        };
        self.state().held_lines.insert(shell, line);
        self.try_line_after(hold.wait_ms(now), task_id, terminal);
        Ok(())
    }

    fn try_line_after(&self, ms: u64, task_id: &str, terminal: &str) {
        let run = self.weak();
        let [task_id, terminal] = [task_id, terminal].map(str::to_string);
        self.options.terminals.scheduler().after(ms, move || {
            let Some(run) = run.upgrade() else {
                return;
            };
            // The checks may run `ps`, which must not hold the timers.
            run.background(move |run| run.try_line(&task_id, &terminal));
        });
    }

    fn try_line(&self, task_id: &str, terminal: &str) {
        let shell = key(task_id, terminal);
        let line = self.state().held_lines.get(&shell).cloned();
        let Some(mut line) = line else {
            return;
        };
        let Some(state) = self.lane_of_line(task_id, terminal, &line) else {
            self.drop_line(&shell, &line);
            return;
        };
        if state == TaskState::Failed {
            // The owner sees the failure. Their Resume takes the text.
            self.try_line_after(HOLD_MS, task_id, terminal);
            return;
        }
        let now = self.options.terminals.scheduler().now();
        if state == TaskState::NeedsInput {
            // It waits for the owner already: a second question would hide the first.
            let mut state = self.state();
            let held = state.held_lines.get_mut(&shell);
            if let Some(held) = held.filter(|held| **held == line) {
                held.tell_at = now.saturating_add(PATIENCE_MS);
                line = held.clone();
            }
        }
        let runs = self.agent_runs(task_id, terminal);
        let hold = self.typing_hold(task_id, terminal);
        // Typing and loading end by themselves.
        let passes = |hold: Hold| matches!(hold, Hold::Typing { .. } | Hold::Loading { .. });
        let late = now >= line.tell_at;
        if let Some(hold) = hold.filter(|hold| runs && (!late || passes(*hold))) {
            self.try_line_after(hold.wait_ms(now), task_id, terminal);
            return;
        }
        if !self.drop_line(&shell, &line) {
            // A newer text came in between, with a timer of its own.
            return;
        }
        let why = match hold {
            _ if !runs => "its agent ended first".to_string(),
            Some(hold) => hold.why().to_string(),
            None => match self.options.terminals.paste(task_id, &line.text, terminal) {
                Ok(()) => return,
                Err(error) => error.to_string(),
            },
        };
        self.tell_not_sent(task_id, terminal, &line, &why);
    }

    /// Forgets a text that waits. False when it is not the one that waits now.
    fn drop_line(&self, shell: &str, line: &Line) -> bool {
        let mut state = self.state();
        let same = state.held_lines.get(shell) == Some(line);
        if same {
            state.held_lines.remove(shell);
        }
        same
    }

    /// The state of the stage that a text waits for. None when the text is no longer wanted.
    fn lane_of_line(&self, task_id: &str, terminal: &str, line: &Line) -> Option<TaskState> {
        let task = self.task(task_id).ok()?;
        let step = self.step_of(&task).ok()?;
        let here = step.stages().iter().any(|stage| stage.id == line.stage);
        if task.state.is_finished()
            || !here
            || self.last_start(task_id, &line.stage).seq != line.round
        {
            return None;
        }
        let state = lane_state(&task, &step, &line.stage);
        let terminals = &self.options.terminals;
        let wanted = if line.go_on {
            // No event tells of the owner's line: the prompt hook of a stage that is running
            // already logs nothing.
            let pushed = terminals.entered_since(task_id, terminal, line.asked_at);
            state == TaskState::Running && !pushed
        } else {
            matches!(
                state,
                TaskState::Running | TaskState::Idle | TaskState::NeedsInput | TaskState::Failed
            )
        };
        wanted.then_some(state)
    }

    /// Asks the owner, and keeps the text in the question for the next Resume.
    fn tell_not_sent(&self, task_id: &str, terminal: &str, line: &Line, why: &str) {
        let message = format!(
            "Natamux could not type the prompt of the {} stage: {why}. Resume the stage to get it \
             typed",
            line.stage
        );
        let payload = json!({
            "reason": PROMPT_NOT_SENT,
            "message": message,
            "stage": line.stage,
            "terminal": terminal,
            UNSENT_TEXT: line.text,
        });
        if let Err(error) = self.apply_system(task_id, "agent.asked", payload) {
            eprintln!("Could not tell that {task_id} got no prompt: {error}");
        }
    }

    /// The daemon stops, and a text that waits lives in memory only. The question keeps it for the
    /// Resume after the restart. A go-on text is not kept: the restart cuts that turn, and its
    /// Resume has a text of its own.
    pub fn tell_held_lines(&self) {
        let lines = std::mem::take(&mut self.state().held_lines);
        for (shell, line) in lines {
            if let Some((task_id, terminal)) = shell.split_once('/')
                && !line.go_on
                && self.lane_of_line(task_id, terminal, &line).is_some()
            {
                self.tell_not_sent(task_id, terminal, &line, "Natamux stopped first");
            }
        }
    }

    /// Whether the next Resume of a stage types a text that the owner was asked about.
    pub(super) fn is_owed(&self, task_id: &str, stage_id: &str) -> bool {
        owed_in(&self.events(task_id), stage_id, false).is_some()
    }

    /// The text that the agent of a stage still has to get, for the Resume at hand: one that waits
    /// for the terminal now, or one that the owner was asked about.
    pub(super) fn owed_text(
        &self,
        task_id: &str,
        stage_id: &str,
        terminal: &str,
    ) -> Option<String> {
        let waits = self.state().held_lines.remove(&key(task_id, terminal));
        waits
            .filter(|line| !line.go_on && line.stage == stage_id)
            .filter(|line| line.round == self.last_start(task_id, stage_id).seq)
            .map(|line| line.text)
            .or_else(|| owed_in(&self.events(task_id), stage_id, true))
    }

    /// An agent at the menu of its plan limit gets no text: a line of it can cost money. Its shell
    /// ends here, and the caller starts it again on its session. True when it ended.
    pub(super) fn end_at_limit(&self, task_id: &str, terminal: &str) -> bool {
        let menu = self.options.terminals.menu(task_id, terminal);
        let ends = menu == Some(Menu::PlanLimit) && self.agent_runs(task_id, terminal);
        if ends {
            self.close_shell_now(task_id, terminal);
        }
        ends
    }

    /// Refuses an act of a person whose text could not be typed: an answer right away is better
    /// than a stage that looks at work and waits. What passes by itself is no reason, nor is the
    /// menu of a plan limit, whose agent starts again.
    fn refuse_held(&self, task_id: &str, terminal: &str) -> StageResult<()> {
        let hold = self.typing_hold(task_id, terminal);
        let held = matches!(hold, Some(Hold::Unsent | Hold::Menu(Menu::Question)));
        match hold.filter(|_| held && self.agent_runs_now(task_id, terminal)) {
            Some(hold) => Err(not_sent(task_id, hold)),
            None => Ok(()),
        }
    }

    /// Before a message of a person goes to an agent that runs. A dialog is no reason here: a phone
    /// reply answers it, and `refuse_open_dialog` keeps the other messages out. An agent that a
    /// person started is on their screen, so they see when it is up.
    pub fn refuse_message(&self, task_id: &str, terminal: &str) -> StageResult<()> {
        let hold = self.typing_hold(task_id, terminal);
        let launched = || self.state().launched.contains_key(&key(task_id, terminal));
        match hold {
            Some(hold @ (Hold::Unsent | Hold::Menu(Menu::PlanLimit))) => {
                Err(not_sent(task_id, hold))
            }
            Some(hold @ Hold::Loading { .. }) if launched() => Err(not_sent(task_id, hold)),
            _ => Ok(()),
        }
    }

    /// Before a person sends a task back to the stage `to`, whose agent may still run.
    pub fn refuse_held_reopen(&self, task: &Task, to: &str) -> StageResult<()> {
        let steps = self.steps(task)?;
        for step in steps.iter() {
            for stage in step.stages() {
                let named = step.id() == to || stage.id == to;
                if named && self.has_agent(task, stage) {
                    let terminal = self.start_terminal(task, &stage.id)?;
                    self.refuse_held(&task.id, &terminal)?;
                }
            }
        }
        Ok(())
    }

    /// Before a person resumes a stage. `picked`: the agent that takes over, whose start ends the
    /// other one. A stage whose agent gets no text now has nothing to refuse.
    pub fn refuse_held_resume(
        &self,
        task_id: &str,
        stage_id: Option<&str>,
        picked: Option<&str>,
    ) -> StageResult<()> {
        let task = self.task(task_id)?;
        let Ok(step) = self.step_of(&task) else {
            return Ok(());
        };
        for stage in step.stages() {
            let waits = matches!(
                lane_state(&task, &step, &stage.id),
                TaskState::Idle | TaskState::NeedsInput | TaskState::Failed
            );
            let types = || {
                self.is_owed(task_id, &stage.id)
                    || self.cut_prompt(task_id, &stage.id).is_some()
                    || self.ended_turn(task_id, &stage.id)
            };
            if !waits || stage_id.is_some_and(|named| named != stage.id) || !types() {
                continue;
            }
            let terminal = self.terminal_of(&task, &stage.id)?;
            if !picked.is_some_and(|agent| self.gives_way(task_id, &terminal, agent)) {
                self.refuse_held(task_id, &terminal)?;
            }
        }
        Ok(())
    }
}

fn not_sent(task_id: &str, hold: Hold) -> StageError {
    let why = hold.why();
    action(format!(
        "Nothing was sent to {task_id}, as {why}. Try again after that"
    ))
}

/// The text of the newest `PROMPT_NOT_SENT` of this round of a stage. None once a Resume got it.
/// `resuming`: the Resume at hand is in the log already, and does not count. A stage that waits for
/// the owner or failed refuses the question, but its text is owed all the same.
fn owed_in(events: &[StoredEvent], stage_id: &str, resuming: bool) -> Option<String> {
    let mut resumed = !resuming;
    let not_sent = |event: &TaskEvent| payload_text(event, "reason") == Some(PROMPT_NOT_SENT);
    let newest_first = events.iter().rev();
    let told = newest_first.filter(|stored| stored.accepted || not_sent(&stored.event));
    for event in told.map(|stored| &stored.event) {
        if of_other_stage(event, stage_id) {
            continue;
        }
        match event.kind.as_str() {
            "stage.started" => return None,
            "agent.resumed" if event.source != "agent" => {
                if resumed {
                    return None;
                }
                resumed = true;
            }
            "agent.asked" if not_sent(event) => {
                let text = event.payload.get(UNSENT_TEXT).and_then(Value::as_str);
                return text.map(String::from);
            }
            _ => {}
        }
    }
    None
}
