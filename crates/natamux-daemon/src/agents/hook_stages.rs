//! What the hook service needs to know about stages and shells, apart from the service itself.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};

use natamux_agents::hooks::Signal;
use natamux_proto::tasks::task::{Task, TaskState};

use crate::stages::runner::StageRunner;

/// The stage a terminal works on, and the state of its lane.
pub type Lane = (String, TaskState);

/// The state of an agent in a shell that no stage uses. A turn end is idle and a question waits
/// for the user, as for the task's own agent.
pub(super) fn shell_state_of(signal: Signal) -> TaskState {
    match signal {
        Signal::Prompt | Signal::Activity | Signal::TurnPaused => TaskState::Running,
        Signal::TurnEnded => TaskState::Idle,
        Signal::Asking | Signal::TurnAsked => TaskState::NeedsInput,
        Signal::Failed => TaskState::Failed,
    }
}

/// The shells that no stage uses whose agent showed a menu last, not a typed question: their
/// state alone does not tell the two apart. By "<task>/<terminal>".
#[derive(Default)]
pub(super) struct MenuShells(Mutex<HashSet<String>>);

impl MenuShells {
    fn lock(&self) -> MutexGuard<'_, HashSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn note(&self, task_id: &str, terminal: &str, signal: Signal) {
        let shell = format!("{task_id}/{terminal}");
        if signal == Signal::Asking {
            self.lock().insert(shell);
        } else {
            self.lock().remove(&shell);
        }
    }

    pub(super) fn has(&self, task_id: &str, terminal: &str) -> bool {
        self.lock().contains(&format!("{task_id}/{terminal}"))
    }
}

/// What the hook service needs to know about stages: which stage a terminal works on (None for
/// none, and for a command stage, whose command runs in a terminal of its own), and whether a
/// turn end in a terminal follows a report (see `StageRun`).
pub trait StageLookup: Send + Sync {
    fn lane_for(&self, task: &Task, terminal: Option<&str>) -> Result<Option<Lane>, String>;
    fn take_report(&self, task_id: &str, terminal: &str) -> bool;
    /// The stage reported from this terminal whose turn end has not come yet, without taking it.
    fn report_of(&self, _task_id: &str, _terminal: &str) -> Option<String> {
        None
    }
    /// See `TerminalService::note_text_back`. Told before the task moves, so nothing is typed
    /// onto that text.
    fn note_text_back(&self, _task_id: &str, _terminal: &str, _back: bool) {}
}

impl StageLookup for StageRunner {
    fn lane_for(&self, task: &Task, terminal: Option<&str>) -> Result<Option<Lane>, String> {
        self.run
            .lane_for(task, terminal)
            .map_err(|error| error.to_string())
    }

    fn take_report(&self, task_id: &str, terminal: &str) -> bool {
        self.run.take_report(task_id, terminal)
    }

    fn report_of(&self, task_id: &str, terminal: &str) -> Option<String> {
        self.run.report_of(task_id, terminal)
    }

    fn note_text_back(&self, task_id: &str, terminal: &str, back: bool) {
        let terminals = &self.run.options.terminals;
        terminals.note_text_back(task_id, terminal, back);
    }
}

/// No stages: the task's own stage and state, and no report.
pub struct NoStages;

impl StageLookup for NoStages {
    fn lane_for(&self, task: &Task, _terminal: Option<&str>) -> Result<Option<Lane>, String> {
        Ok(Some((task.stage.clone(), task.state)))
    }

    fn take_report(&self, _task_id: &str, _terminal: &str) -> bool {
        false
    }
}
