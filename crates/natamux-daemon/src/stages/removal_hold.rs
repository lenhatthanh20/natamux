//! While the workspace of a task is removed, nothing starts in its folder: a cleanup script may run
//! there for minutes, and the folder goes right after it. A shell and a start by a person are
//! refused. A stage waits, and starts when the workspace stays.

use natamux_proto::events::task_event::TaskEvent;
use natamux_proto::tasks::task::TaskState;

use crate::stages::errors::StageResult;
use crate::stages::run::StageRun;
use crate::terminals::types::TerminalError;

/// The stage starts of a task that came during its removal.
#[derive(Default)]
pub(super) struct HeldStages {
    any: bool,
    /// The newest one, for the reason of a send back.
    cause: Option<TaskEvent>,
}

impl StageRun {
    /// The removal of the task's workspace begins (`hold`), or it is over. A stage that waited
    /// starts then; without a workspace it waits for the next one.
    pub fn hold_starts(&self, task_id: &str, hold: bool) {
        if hold {
            let held = HeldStages::default();
            self.state().removing.insert(task_id.into(), held);
        }
        self.options.terminals.refuse_starts(task_id, hold);
        if hold {
            return;
        }
        let held = self.state().removing.remove(task_id);
        if let Some(held) = held.filter(|held| held.any) {
            let states = [TaskState::Ready, TaskState::Draft];
            self.start_in_background(task_id, &states, held.cause);
        }
        self.start_waiting_for_slot();
    }

    pub(super) fn is_removing(&self, task_id: &str) -> bool {
        self.state().removing.contains_key(task_id)
    }

    /// Whether the start of a stage waits for the end of a removal.
    pub(super) fn held_by_removal(&self, task_id: &str, cause: Option<&TaskEvent>) -> bool {
        let mut state = self.state();
        let Some(held) = state.removing.get_mut(task_id) else {
            return false;
        };
        held.any = true;
        if cause.is_some() {
            held.cause = cause.cloned();
        }
        true
    }

    pub(super) fn refuse_in_removal(&self, task_id: &str) -> StageResult<()> {
        if self.is_removing(task_id) {
            return Err(TerminalError::Removing(task_id.into()).into());
        }
        Ok(())
    }
}
