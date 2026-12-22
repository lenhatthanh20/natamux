//! Whether the agent of a terminal shows a permission or option menu, as far as its hooks or its
//! bell told. Text and Enter typed then would pick an answer that the sender never saw.

use natamux_agents::hooks::Wait;
use natamux_proto::tasks::task::{Task, TaskState};

use super::errors::HookError;
use super::hook_service::HookService;
use super::hook_waits::wait_at_end;
use crate::tasks::errors::TaskError;

impl HookService {
    pub fn dialog_open(&self, task: &Task, terminal: &str) -> Result<bool, HookError> {
        let lane = if task.state.is_finished() {
            None
        } else {
            let found = self.stages.lane_for(task, Some(terminal));
            found.map_err(HookError::Failed)?
        };
        let Some((stage, state)) = lane else {
            let asks = self.shell_state(&task.id, terminal) == Some(TaskState::NeedsInput);
            return Ok(asks && self.menus.has(&task.id, terminal));
        };
        if state != TaskState::NeedsInput {
            return Ok(false);
        }
        let read = self.tasks.last_events(&task.id)?;
        let tail = |limit| read.read(limit).map_err(TaskError::Failed);
        let wait = wait_at_end(tail, &stage, &task.stage, terminal, None, false)?;
        Ok(wait == Wait::Hook)
    }
}
