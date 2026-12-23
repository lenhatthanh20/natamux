//! The turns of Codex that send no hook for a while. Codex runs no hook for a turn that fails, such
//! as at its usage limit, so its lane would look at work with nobody told why. After a few silent
//! minutes the end of the session file is read once, and a turn that failed there counts as a
//! failed hook of any other agent does.

use std::sync::Arc;

use natamux_agents::hooks::codex::failed_turn;
use natamux_agents::usage::limits::read_codex_limits;
use natamux_agents::usage::session_file;
use natamux_proto::tasks::task::TaskState;

use super::agent_exit::stage_left;
use super::codex_turns::{CODEX, SilentTurn};
use super::errors::HookError;
use super::hook_service::HookService;
use super::usage_service::UsageService;
use crate::shared::scheduler::Scheduler;

impl HookService {
    /// Whether the lane of a terminal still counts on its agent, for a turn that ended with no
    /// hook.
    pub(super) fn lane_works(&self, task_id: &str, terminal: &str) -> Result<bool, HookError> {
        let task = self.tasks.get_shared(task_id)?;
        if task.state.is_finished() {
            return Ok(false);
        }
        let lane = self
            .stages
            .lane_for(&task, Some(terminal))
            .map_err(HookError::Failed)?;
        // A lane that waits for the user already says why, and the checks of a stage reported
        // with `natamux done` go on without the agent.
        Ok(matches!(lane, Some((_, TaskState::Running)))
            && stage_left(&self.tasks, task_id, terminal).is_some())
    }

    /// Fails the lane of a silent turn when its session file tells that the turn failed.
    fn fail_silent(&self, turn: &SilentTurn, usage: &UsageService) -> Result<(), HookError> {
        let home = &self.options.home;
        let Some(hook) = failed_turn(&turn.file, home) else {
            return Ok(());
        };
        let (task_id, terminal) = (turn.task_id.as_str(), turn.terminal.as_str());
        if !self.lane_works(task_id, terminal)? {
            return Ok(());
        }
        // Before the event: its reason says when the plan resets.
        if let Some(path) = session_file(&turn.file, home)
            && let Some(windows) = read_codex_limits(&path)
        {
            usage.set_limits(CODEX, windows);
        }
        if self.open_turns.take(turn) {
            self.apply(CODEX, hook, Some(task_id), Some(terminal), false)?;
        }
        Ok(())
    }
}

/// Checks once a minute from now on, for as long as the hook service lives.
pub fn watch(
    scheduler: &Arc<Scheduler>,
    minute_ms: u64,
    hooks: &Arc<HookService>,
    usage: &Arc<UsageService>,
) {
    let (timers, service) = (Arc::downgrade(scheduler), Arc::downgrade(hooks));
    let usage = Arc::clone(usage);
    scheduler.after(minute_ms, move || {
        let (Some(scheduler), Some(hooks)) = (timers.upgrade(), service.upgrade()) else {
            return;
        };
        let silent = hooks.open_turns.check();
        // No thread for an empty round.
        if !silent.is_empty() {
            let (hooks, usage) = (Arc::clone(&hooks), Arc::clone(&usage));
            // It reads files and writes events, so it must not hold the timers.
            scheduler.off_thread(move || {
                for turn in silent {
                    if let Err(error) = hooks.fail_silent(&turn, &usage) {
                        eprintln!("Could not check the turn of {}: {error}", turn.task_id);
                    }
                }
            });
        }
        watch(&scheduler, minute_ms, &hooks, &usage);
    });
}
