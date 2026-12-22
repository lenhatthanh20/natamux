//! The setup script of a new worktree runs in Terminal 1, beside the stage engine. Nobody watches
//! a subtask, so its agent waits for the script: after a failed one it would work on a broken
//! tree. The lane then asks the owner in place of starting the agent, and its parent hears it as
//! any other question. A task of a person's own starts its agent at once, as before; a failed
//! script is only written down.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use natamux_proto::events::task_event::TaskEvent;
use natamux_proto::stages::schema::Stage;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::{lane_state, run_by_agent};
use natamux_stages::checks::current_head;
use serde_json::{Map, Value, json};

use crate::agents::lane_report::{SETUP_FAILED, SETUP_SLOW};
use crate::agents::launch_text::{failed_code, mark_at, tail};
use crate::stages::errors::StageResult;
use crate::stages::picked_agent::{HeldPick, Pick};
use crate::stages::run::{StageRun, key};
use crate::stages::runner::payload_text;
use crate::terminals::limits::MAIN_TERMINAL;
use crate::workspaces::setup_script::{SETUP_ENDED_TITLE, WORKSPACE_WARNING_EVENT};

/// The `kind` of the warning that agents wait for a script. That of a failed one is
/// `SETUP_FAILED`.
const SETUP_RUNNING: &str = "setup-running";

/// Longer than the mark of an ended script, which can come in two pieces.
const MARK_UNITS: usize = 128;

#[derive(PartialEq)]
enum Phase {
    Running,
    /// Its end was seen, and is dealt with on another thread.
    Ending,
    /// Why no agent starts.
    Failed(String),
}

/// A start by hand, or by `task create --start`, that waits for the script.
struct HeldStart {
    /// As the person named it: with no agent, each stage goes on with the one it has.
    pick: HeldPick,
    prompt: Option<String>,
}

struct Setup {
    phase: Phase,
    /// The agent waits: the task is a subtask.
    holds: bool,
    /// The stages came to their agent while the script ran.
    lanes: bool,
    start: Option<HeldStart>,
    /// The script runs for too long: the owner is asked, and its end still counts.
    slow: bool,
    /// The owner was asked about the script, so a start after that is their answer.
    told: bool,
    /// The end of the terminal's output.
    tail: String,
}

impl Setup {
    fn new(holds: bool, phase: Phase) -> Setup {
        Setup {
            phase,
            holds,
            lanes: false,
            start: None,
            slow: false,
            told: false,
            tail: String::new(),
        }
    }

    /// What to ask the owner in place of a start: the reason and the message. None while the
    /// agent only waits.
    fn question(&self) -> Option<(&'static str, String)> {
        match &self.phase {
            Phase::Failed(cause) => Some((
                SETUP_FAILED,
                format!(
                    "{cause}, so no agent started. Fix it in Terminal {MAIN_TERMINAL}, then \
                     resume the stage"
                ),
            )),
            Phase::Running if self.slow => Some((
                SETUP_SLOW,
                format!(
                    "The setup script still runs, so no agent started yet. Look at Terminal \
                     {MAIN_TERMINAL}: the agent starts when the script is done"
                ),
            )),
            _ => None,
        }
    }
}

type ByTask = HashMap<String, Setup>;

/// The setup scripts that run or failed, by task.
#[derive(Default)]
pub(super) struct Setups {
    by_task: Mutex<ByTask>,
    /// How many run, read for every chunk of output with no lock.
    running: AtomicUsize,
}

impl Setups {
    fn lock(&self) -> MutexGuard<'_, ByTask> {
        self.by_task.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change<T>(&self, change: impl FnOnce(&mut ByTask) -> T) -> T {
        let mut all = self.lock();
        let result = change(&mut all);
        let running = all.values().filter(|setup| setup.phase == Phase::Running);
        self.running.store(running.count(), Ordering::SeqCst);
        result
    }

    pub(super) fn forget(&self, task_id: &str) {
        self.change(|all| all.remove(task_id));
    }

    /// An agent started in the task: a person went on after a failed or a slow script.
    pub(super) fn forget_asked(&self, task_id: &str) {
        self.change(|all| {
            let asks = |setup: &Setup| setup.question().is_some();
            if all.get(task_id).is_some_and(asks) {
                all.remove(task_id);
            }
        });
    }

    /// The running script of the task is over. False when none runs.
    fn end(&self, task_id: &str) -> bool {
        self.change(|all| match all.get_mut(task_id) {
            Some(setup) if setup.phase == Phase::Running => {
                setup.phase = Phase::Ending;
                true
            }
            _ => false,
        })
    }
}

impl StageRun {
    /// The setup script of a new worktree is about to run. Called before the task has its
    /// workspace, so no agent starts first.
    pub fn setup_starts(&self, task: &Task) {
        let setup = Setup::new(task.parent_id.is_some(), Phase::Running);
        self.setups.change(|all| all.insert(task.id.clone(), setup));
    }

    /// The daemon stops and ends the shells: no script failed. The task's log tells the next start
    /// which agents waited (`setup_cut_off`).
    pub fn forget_setups(&self) {
        self.setups.change(ByTask::clear);
    }

    /// Output of a terminal, read for the mark of an ended script while one runs.
    pub(super) fn read_setup(&self, task_id: &str, terminal: &str, data: &[u8]) {
        if terminal != MAIN_TERMINAL || self.setups.running.load(Ordering::SeqCst) == 0 {
            return;
        }
        let code = {
            let mut all = self.setups.lock();
            let Some(setup) = all.get_mut(task_id) else {
                return;
            };
            let text = std::mem::take(&mut setup.tail) + &String::from_utf8_lossy(data);
            let mark = mark_at(&text, SETUP_ENDED_TITLE);
            let code = mark.and_then(|mark| failed_code(&text, mark));
            setup.tail = tail(text, MARK_UNITS);
            code
        };
        if let Some(code) = code {
            self.setup_ended(task_id, code);
        }
    }

    /// The script of a task runs for a long time. It may wait for input, or never end, so the owner
    /// is asked when an agent waits for it. When it ends after all, the agent starts.
    pub fn setup_slow(&self, task_id: &str) {
        let asks = self.setups.change(|all| {
            let running = |setup: &&mut Setup| setup.phase == Phase::Running && setup.holds;
            all.get_mut(task_id).filter(running).is_some_and(|setup| {
                setup.slow = true;
                setup.told = setup.lanes || setup.start.is_some();
                setup.told
            })
        });
        if !asks {
            return;
        }
        let id = task_id.to_string();
        self.background_start(task_id, move |run, before| {
            if let Some(before) = before {
                before.wait();
            }
            if let Err(error) = run.start_waiting_lanes(&id) {
                eprintln!("Could not ask about the setup script of {id}: {error}");
            }
        });
    }

    /// The shell of a terminal closed: a script that still ran there ended with it.
    pub fn setup_shell_closed(&self, task_id: &str, terminal: &str) {
        if terminal == MAIN_TERMINAL {
            self.setup_ended(task_id, None);
        }
    }

    /// The setup script of a task ended with `code`; None when it did not get to its end. Starts
    /// what waited for it, or asks the owner. Does nothing when no script of the task runs.
    pub fn setup_ended(&self, task_id: &str, code: Option<i64>) {
        if !self.setups.end(task_id) {
            return;
        }
        let id = task_id.to_string();
        self.background_start(task_id, move |run, before| {
            // A start that saw the script run ends before the stages start again here.
            if let Some(before) = before {
                before.wait();
            }
            if let Err(error) = run.after_setup(&id, code) {
                eprintln!("Could not go on with {id} after its setup script: {error}");
            }
        });
    }

    fn after_setup(&self, task_id: &str, code: Option<i64>) -> StageResult<()> {
        let task = self.task(task_id)?;
        let over = task.state.is_finished() || task.workspace.is_none();
        if code == Some(0) || over {
            let ended = self.setups.change(|all| all.remove(task_id));
            let Some(setup) = ended.filter(|_| !over) else {
                return Ok(());
            };
            if setup.slow {
                self.take_back_question(task_id)?;
            }
            return self.start_held(task_id, setup);
        }
        let cause = match code {
            Some(code) => format!("The setup script failed with exit code {code}"),
            None => "The setup script did not run to its end".to_string(),
        };
        let warning = json!({ "kind": SETUP_FAILED, "code": code, "message": cause });
        self.record(task_id, WORKSPACE_WARNING_EVENT, warning)?;
        let (held, slow) = self.setups.change(|all| match all.get_mut(task_id) {
            Some(setup) if setup.holds => {
                setup.phase = Phase::Failed(cause);
                setup.told = setup.lanes || setup.start.is_some();
                (setup.told, setup.slow)
            }
            _ => {
                all.remove(task_id);
                (false, false)
            }
        });
        if held {
            if slow {
                self.take_back_question(task_id)?;
            }
            // The stages meet the failed script and ask, in place of starting an agent.
            self.start_waiting_lanes(task_id)?;
        }
        Ok(())
    }

    /// The slow script ended: the lanes that asked about it are ready again.
    fn take_back_question(&self, task_id: &str) -> StageResult<()> {
        let task = self.task(task_id)?;
        let step = self.step_of(&task)?;
        for stage in step.stages() {
            let asks = lane_state(&task, &step, &stage.id) == TaskState::NeedsInput;
            if asks && run_by_agent(stage) {
                self.apply_system(task_id, "agent.stopped", json!({ "stage": stage.id }))?;
            }
        }
        Ok(())
    }

    fn start_held(&self, task_id: &str, setup: Setup) -> StageResult<()> {
        let Some(start) = setup.start else {
            return if setup.lanes {
                self.start_waiting_lanes(task_id)
            } else {
                Ok(())
            };
        };
        let (pick, prompt) = (start.pick.get(), start.prompt.as_deref());
        // As in a new workspace with no script: the stage prompt first, then the person's own.
        if setup.lanes && prompt.is_some() {
            self.start_lanes_with(task_id, pick)?;
        }
        self.start_picked(task_id, pick, prompt)?;
        Ok(())
    }

    fn start_waiting_lanes(&self, task_id: &str) -> StageResult<()> {
        self.start_lanes(task_id, &[TaskState::Ready, TaskState::Draft], None)
    }

    /// Whether the agent of a stage may not start because of the setup script. While the script
    /// runs the stage waits; after a failed or a slow one it starts with a question to the owner.
    pub(super) fn held_by_setup(&self, task: &Task, stage: &Stage) -> StageResult<bool> {
        let (question, first) = {
            let mut all = self.setups.lock();
            let Some(setup) = all.get_mut(&task.id).filter(|setup| setup.holds) else {
                return Ok(false);
            };
            let question = setup.question();
            setup.told |= question.is_some();
            let first = !setup.lanes && setup.start.is_none();
            setup.lanes = true;
            (question, first)
        };
        let Some((reason, message)) = question else {
            if first {
                self.log_hold(&task.id);
            }
            return Ok(true);
        };
        let workspace = task.workspace.as_deref().map(Path::new);
        let mut extra = Map::new();
        extra.insert("head".into(), json!(workspace.and_then(current_head)));
        if self.mark_started(task, stage, extra)? {
            let question = json!({
                "stage": stage.id,
                "terminal": self.terminal_of(task, &stage.id)?,
                "reason": reason,
                "message": message,
            });
            self.apply_system(&task.id, "agent.asked", question)?;
        }
        Ok(true)
    }

    /// A person goes on with a stage that asked about the setup script. It never had an agent, so
    /// it starts as a new one, with the work of other tasks and the agent they pick for it now
    /// (`picked`). False for any other stage.
    pub(super) fn start_after_question(
        &self,
        task: &Task,
        stage: &Stage,
        picked: Option<&str>,
    ) -> StageResult<bool> {
        if !self.asked_about_setup(&task.id, &stage.id) {
            return Ok(false);
        }
        let stopped = self.apply_system(&task.id, "agent.stopped", json!({ "stage": stage.id }))?;
        if !stopped.accepted {
            return Ok(false);
        }
        let before = self.picked_before_setup(&task.id, &stage.id);
        let before = before.filter(|_| !self.state().chosen_agents.contains_key(&task.id));
        let chosen = picked
            .map(|agent| (key(&task.id, &stage.id), agent.to_string()))
            .or(before);
        if let Some((name, agent)) = &chosen {
            let mut state = self.state();
            state.chosen_agents.insert(name.clone(), agent.clone());
        }
        self.setups.forget(&task.id);
        let started = self.start_stage(&task.id, stage, None);
        if let Some((name, _)) = &chosen {
            self.state().chosen_agents.remove(name);
        }
        started.map(|()| true)
    }

    /// Whether the newest start of the stage was only a question about the setup script. Read from
    /// the log: the question outlives the daemon.
    fn asked_about_setup(&self, task_id: &str, stage_id: &str) -> bool {
        let events = self.events(task_id);
        let of_stage =
            |event: &TaskEvent| payload_text(event, "stage").is_none_or(|stage| stage == stage_id);
        let asks = |event: &TaskEvent| {
            let reason = payload_text(event, "reason").unwrap_or_default();
            event.kind == "agent.asked" && [SETUP_FAILED, SETUP_SLOW].contains(&reason)
        };
        let starts =
            |event: &TaskEvent| ["agent.launched", "stage.started"].contains(&event.kind.as_str());
        let mut newest_first = events.iter().rev().map(|stored| &stored.event);
        let newest = newest_first.find(|event| of_stage(event) && (asks(event) || starts(event)));
        newest.is_some_and(asks)
    }

    /// Keeps a start by hand for the end of the setup script. False when nothing holds it. After
    /// a failed or a slow script it holds back the start that made the workspace (`made`), and one
    /// that comes before the owner was asked: the stage asks then.
    pub(super) fn hold_start(
        &self,
        task_id: &str,
        pick: Pick<'_>,
        prompt: Option<&str>,
        made: bool,
    ) -> StageResult<bool> {
        let (asks, first) = {
            let mut all = self.setups.lock();
            let Some(setup) = all.get_mut(task_id).filter(|setup| setup.holds) else {
                return Ok(false);
            };
            let asks = setup.question().is_some();
            if asks && setup.told && !made {
                drop(all);
                self.setups.forget(task_id);
                return Ok(false);
            }
            setup.told |= asks;
            let first = !setup.lanes && setup.start.is_none();
            setup.start = Some(HeldStart {
                pick: HeldPick::new(pick),
                prompt: prompt.map(String::from),
            });
            (asks, first)
        };
        if asks {
            self.start_waiting_lanes(task_id)?;
        } else if first {
            self.log_hold(task_id);
        }
        Ok(true)
    }

    /// Whether a start by hand waits for the setup script to end.
    pub fn waits_for_setup(&self, task_id: &str) -> bool {
        let all = self.setups.lock();
        all.get(task_id)
            .is_some_and(|setup| setup.start.is_some() && !matches!(setup.phase, Phase::Failed(_)))
    }

    /// The agent a person picked for a stage before the script failed, after its name in
    /// `chosen_agents`: Resume starts that one.
    pub(super) fn picked_before_setup(&self, task: &str, stage: &str) -> Option<(String, String)> {
        let all = self.setups.lock();
        let pick = all.get(task)?.start.as_ref()?.pick.get();
        Some((pick.name_in(task), pick.agent_for(stage)?.to_string()))
    }

    /// In the task's log too: a restart of the daemon ends the script.
    fn log_hold(&self, task_id: &str) {
        let message = "The agent starts when the setup script is done";
        let note = json!({ "kind": SETUP_RUNNING, "message": message });
        if let Err(error) = self.record(task_id, WORKSPACE_WARNING_EVENT, note) {
            eprintln!("The hold of {task_id} is not logged: {error}");
        }
    }

    /// At the daemon's start: a setup script that agents waited for ended with the daemon before,
    /// which counts as failed. One that failed with nobody asked still holds the next start.
    pub(super) fn setup_cut_off(&self, task: &Task) {
        if task.parent_id.is_none() || task.workspace.is_none() {
            return;
        }
        let events = self.events(&task.id);
        let mut newest_first = events.iter().rev().map(|stored| &stored.event);
        // A stage that started went on, or asked the owner already. A question about a script that
        // still ran is no longer true.
        let is_slow = |payload: &Map<String, Value>| {
            payload.get("reason").and_then(Value::as_str) == Some(SETUP_SLOW)
        };
        let last = newest_first.find(|event| {
            ["agent.launched", "stage.started"].contains(&event.kind.as_str())
                || setup_kind(&event.payload).is_some()
                || is_slow(&event.payload)
        });
        let Some(last) = last else {
            return;
        };
        let slow = is_slow(&last.payload);
        if !slow && last.kind != WORKSPACE_WARNING_EVENT {
            return;
        }
        if slow || setup_kind(&last.payload) == Some(SETUP_RUNNING) {
            let mut setup = Setup::new(true, Phase::Running);
            setup.lanes = true;
            setup.slow = slow;
            self.setups.change(|all| all.insert(task.id.clone(), setup));
            self.setup_ended(&task.id, None);
            return;
        }
        let message = last.payload.get("message").and_then(Value::as_str);
        let cause = message.unwrap_or("The setup script failed").to_string();
        let setup = Setup::new(true, Phase::Failed(cause));
        self.setups.change(|all| all.insert(task.id.clone(), setup));
    }
}

/// The `kind` of a warning of this file.
fn setup_kind(payload: &Map<String, Value>) -> Option<&str> {
    let kind = payload.get("kind").and_then(Value::as_str);
    kind.filter(|kind| [SETUP_RUNNING, SETUP_FAILED].contains(kind))
}
