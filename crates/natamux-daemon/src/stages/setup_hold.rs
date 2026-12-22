//! The setup script of a new worktree runs in Terminal 1, beside the stage engine. Nobody watches
//! a subtask, so its agent waits for the script: after a failed one it would work on a broken
//! tree. The lane then asks the owner in place of starting the agent, and its parent hears it as
//! any other question. A task of a person's own starts its agent at once, as before; a failed
//! script is only written down.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use natamux_proto::stages::schema::Stage;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::checks::current_head;
use serde_json::{Map, Value, json};

use crate::agents::lane_report::SETUP_FAILED;
use crate::agents::launch_text::{failed_code, mark_at, tail};
use crate::stages::errors::StageResult;
use crate::stages::run::StageRun;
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
    agent: String,
    prompt: Option<String>,
}

struct Setup {
    phase: Phase,
    /// The agent waits: the task is a subtask.
    holds: bool,
    /// The stages came to their agent while the script ran.
    lanes: bool,
    start: Option<HeldStart>,
    /// The owner was asked about the failed script, so a start after that is their answer.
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
            told: false,
            tail: String::new(),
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

    /// An agent started in the task: a person went on after a failed script.
    pub(super) fn forget_failed(&self, task_id: &str) {
        self.change(|all| {
            let failed = |setup: &Setup| matches!(setup.phase, Phase::Failed(_));
            if all.get(task_id).is_some_and(failed) {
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
            return match ended {
                Some(setup) if !over => self.start_held(task_id, setup),
                _ => Ok(()),
            };
        }
        let cause = match code {
            Some(code) => format!("The setup script failed with exit code {code}"),
            None => "The setup script did not run to its end".to_string(),
        };
        let warning = json!({ "kind": SETUP_FAILED, "code": code, "message": cause });
        self.record(task_id, WORKSPACE_WARNING_EVENT, warning)?;
        let held = self.setups.change(|all| match all.get_mut(task_id) {
            Some(setup) if setup.holds => {
                setup.phase = Phase::Failed(cause);
                setup.told = setup.lanes || setup.start.is_some();
                setup.told
            }
            _ => {
                all.remove(task_id);
                false
            }
        });
        if held {
            // The stages meet the failed script and ask, in place of starting an agent.
            self.start_waiting_lanes(task_id)?;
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
        let prompt = start.prompt.as_deref();
        // As in a new workspace with no script: the stage prompt first, then the person's own.
        if setup.lanes && prompt.is_some() {
            self.start_lanes_with(task_id, &start.agent)?;
        }
        self.start_picked(task_id, &start.agent, prompt)?;
        Ok(())
    }

    fn start_waiting_lanes(&self, task_id: &str) -> StageResult<()> {
        self.start_lanes(task_id, &[TaskState::Ready, TaskState::Draft], None)
    }

    /// Whether the agent of a stage may not start because of the setup script. While the script
    /// runs the stage waits; after a failed one it starts with a question to the owner.
    pub(super) fn held_by_setup(&self, task: &Task, stage: &Stage) -> StageResult<bool> {
        let (cause, first) = {
            let mut all = self.setups.lock();
            let Some(setup) = all.get_mut(&task.id).filter(|setup| setup.holds) else {
                return Ok(false);
            };
            if let Phase::Failed(cause) = &setup.phase {
                setup.told = true;
                (Some(cause.clone()), false)
            } else {
                let first = !setup.lanes && setup.start.is_none();
                setup.lanes = true;
                (None, first)
            }
        };
        let Some(cause) = cause else {
            if first {
                self.log_hold(&task.id);
            }
            return Ok(true);
        };
        let workspace = task.workspace.as_deref().map(Path::new);
        let mut extra = Map::new();
        extra.insert("head".into(), json!(workspace.and_then(current_head)));
        if self.mark_started(task, stage, extra)? {
            let message = format!(
                "{cause}, so no agent started. Fix it in Terminal {MAIN_TERMINAL}, then resume \
                 the stage"
            );
            let question = json!({
                "stage": stage.id,
                "terminal": self.terminal_of(task, &stage.id)?,
                "reason": SETUP_FAILED,
                "message": message,
            });
            self.apply_system(&task.id, "agent.asked", question)?;
        }
        Ok(true)
    }

    /// Keeps a start by hand for the end of the setup script. False when nothing holds it. After
    /// a failed script it holds back the start that made the workspace (`made`), and one that
    /// comes before the owner was asked: the stage asks then.
    pub(super) fn hold_start(
        &self,
        task_id: &str,
        agent: &str,
        prompt: Option<&str>,
        made: bool,
    ) -> StageResult<bool> {
        let (failed, first) = {
            let mut all = self.setups.lock();
            let Some(setup) = all.get_mut(task_id).filter(|setup| setup.holds) else {
                return Ok(false);
            };
            let failed = matches!(setup.phase, Phase::Failed(_));
            if failed && setup.told && !made {
                all.remove(task_id);
                return Ok(false);
            }
            setup.told |= failed;
            let first = !setup.lanes && setup.start.is_none();
            setup.start = Some(HeldStart {
                agent: agent.into(),
                prompt: prompt.map(String::from),
            });
            (failed, first)
        };
        if failed {
            self.start_waiting_lanes(task_id)?;
        } else if first {
            self.log_hold(task_id);
        }
        Ok(true)
    }

    /// The agent a person picked before the script failed: Resume starts that one.
    pub(super) fn picked_before_setup(&self, task_id: &str) -> Option<String> {
        let all = self.setups.lock();
        let start = all.get(task_id)?.start.as_ref()?;
        Some(start.agent.clone())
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
        // A stage that started went on, or asked the owner already.
        let last = newest_first.find(|event| {
            ["agent.launched", "stage.started"].contains(&event.kind.as_str())
                || setup_kind(&event.payload).is_some()
        });
        let Some(last) = last.filter(|event| event.kind == WORKSPACE_WARNING_EVENT) else {
            return;
        };
        if setup_kind(&last.payload) == Some(SETUP_RUNNING) {
            let mut setup = Setup::new(true, Phase::Running);
            setup.lanes = true;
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
