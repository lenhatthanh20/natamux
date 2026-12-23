//! What the hook service needs to know about stages and shells, apart from the service itself.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use natamux_agents::hooks::{BACKGROUND, NormalizedHook, SUBAGENT_END, Signal, WAKE_KEY, Wait};
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Map, Value};

use super::failure_cause::names_limit;
use super::hook_activity::is_before_tool;
use super::hook_waits::held_against;
use crate::stages::runner::StageRunner;
use crate::terminals::types::Menu;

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

/// The menus that the agent of a shell shows.
#[derive(Default)]
struct Shown {
    /// The details of each hook that asked and got no answer yet. A subagent can ask beside the
    /// main thread.
    asked: Vec<Map<String, Value>>,
    at_limit: bool,
}

impl Shown {
    fn menu(&self) -> Option<Menu> {
        let asks = (!self.asked.is_empty()).then_some(Menu::Question);
        self.at_limit.then_some(Menu::PlanLimit).or(asks)
    }
}

/// The menus of all shells, whatever stage uses them, by "<task>/<terminal>". The state of a lane
/// does not tell a menu: it moves on with a send back, and a typed question gives the same state.
#[derive(Default)]
pub(super) struct MenuShells(Mutex<HashMap<String, Shown>>);

impl MenuShells {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Shown>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes a hook of a shell, and gives the menu that its agent shows after it.
    pub(super) fn note(
        &self,
        task_id: &str,
        terminal: &str,
        agent: &str,
        hook: &NormalizedHook,
    ) -> Option<Menu> {
        let text = |key: &str| hook.details.get(key).and_then(Value::as_str);
        let name = text("hook").unwrap_or_default();
        let mut shells = self.lock();
        let shell = format!("{task_id}/{terminal}");
        // It can fire before the menu, so it is no proof of an answer.
        if hook.signal == Signal::Activity && is_before_tool(name) {
            return shells.get(&shell).and_then(Shown::menu);
        }
        let mut shown = shells.remove(&shell).unwrap_or_default();
        let woken = text(WAKE_KEY) == Some(BACKGROUND);
        if hook.signal == Signal::Failed || (hook.signal == Signal::Prompt && !woken) {
            shown.asked.clear();
        } else {
            let waits = |asked: &Map<String, Value>| held_against(asked, Some(hook)) != Wait::Hook;
            shown.asked.retain(waits);
        }
        if hook.signal == Signal::Asking {
            shown.asked.push(hook.details.clone());
        } else if text("agentId").is_none() && name != SUBAGENT_END {
            let failed = hook.signal == Signal::Failed && agent == "claude-code";
            shown.at_limit = failed && names_limit(&hook.details);
        }
        let menu = shown.menu();
        if menu.is_some() {
            shells.insert(shell, shown);
        }
        menu
    }

    pub(super) fn has(&self, task_id: &str, terminal: &str) -> bool {
        self.lock().contains_key(&format!("{task_id}/{terminal}"))
    }

    pub(super) fn forget(&self, task_id: &str, terminal: &str) {
        self.lock().remove(&format!("{task_id}/{terminal}"));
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
    /// See `TerminalService::note_menu`. Told before the task moves too.
    fn note_menu(&self, _task_id: &str, _terminal: &str, _menu: Option<Menu>) {}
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

    fn note_menu(&self, task_id: &str, terminal: &str, menu: Option<Menu>) {
        let terminals = &self.run.options.terminals;
        terminals.note_menu(task_id, terminal, menu);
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
