//! The terminals of the typing queue and of the ask route (docs/design-delegation.md, 3.7): which
//! terminal a receiver's lines go to, and what is there.

use std::sync::Arc;

use natamux_core::stages::terminal_lane::{
    PinnedTerminals, stage_of_terminal, stage_terminals, terminal_of_stage_pinned,
};
use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::stages::position::step_to_run;
use natamux_proto::stages::schema::Step;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::lane_state;
use natamux_stages::notice_terminal::recorded_terminal_of_parent;
use natamux_stages::notices::{AgentHere, agent_here};
use serde_json::Value;

use crate::agents::generic_signals::has_hooks;
use crate::agents::notices::{NoticeShells, NoticeTasks, Receiver};
use crate::agents::question_rules::ParentReach;
use crate::stages::runner::StageRunner;
use crate::stages::shells::is_shell;
use crate::tasks::service::TaskService;
use crate::terminals::limits::MAIN_TERMINAL;
use crate::terminals::open_shells::OpenShells;
use crate::terminals::service::TerminalService;

/// The receiver terminal (3.7). `recorded`: the terminal of the agent that made the subtasks, or
/// that asked; none means Terminal 1. `agent_there`: an agent runs, is paused, held or comes back
/// in that terminal.
pub fn pick_receiver(
    task: &Task,
    steps: &[Step],
    pinned: &PinnedTerminals,
    recorded: Option<&str>,
    agent_there: &dyn Fn(&str) -> bool,
) -> Receiver {
    let current = step_to_run(steps, &task.stage);
    let lane_of = |terminal: &str| {
        let step = current.as_ref()?;
        let stage = stage_of_terminal(steps, step, terminal, pinned)?;
        Some(lane_state(task, step, &stage.id))
    };
    let receiver = |terminal: String| {
        let lane = lane_of(&terminal).filter(|_| !task.state.is_finished());
        let state = match lane {
            // A lane whose agent ran `natamux done` waits for the step, as `ready` does: hold.
            Some(TaskState::Done) => TaskState::Ready,
            Some(lane) => lane,
            None => task.state,
        };
        Receiver { terminal, state }
    };
    let recorded = recorded.unwrap_or(MAIN_TERMINAL);
    // A hand terminal also carries NATAMUX_TERMINAL; lines never go there.
    if stage_terminals(steps, pinned)
        .iter()
        .any(|name| name == recorded)
    {
        let at_work = lane_of(recorded).is_some_and(|lane| lane != TaskState::Done);
        // At work without an agent: the owner closed it, so the line is only recorded there.
        if at_work || agent_there(recorded) {
            return receiver(recorded.to_string());
        }
    }
    let fallback = current.as_ref().and_then(|step| {
        let stages = step.stages();
        let first = stages
            .into_iter()
            .find(|stage| lane_state(task, step, &stage.id) != TaskState::Done)?;
        Some(terminal_of_stage_pinned(steps, &first.id, pinned))
    });
    receiver(fallback.unwrap_or_else(|| MAIN_TERMINAL.to_string()))
}

/// A task's terminals, for the typing queue and the ask route.
pub struct MainShells {
    pub terminals: TerminalService,
    pub open_shells: Arc<OpenShells>,
    pub stages: StageRunner,
    pub tasks: TaskService,
}

impl MainShells {
    /// Whether a parent's agent can get a question now: in its receiver terminal.
    pub fn reach_of(&self, parent_id: &str) -> ParentReach {
        let tasks = &self.tasks;
        let terminal = match NoticeTasks::task(tasks, parent_id) {
            Some(parent) => {
                let subtasks = NoticeTasks::subtasks(tasks, parent_id).into_iter();
                let subtasks: Vec<(Task, Vec<StoredEvent>)> = subtasks
                    .map(|subtask| {
                        let events = NoticeTasks::events(tasks, &subtask.id);
                        (subtask, events)
                    })
                    .collect();
                let recorded = recorded_terminal_of_parent(&subtasks);
                self.receiver(&parent, recorded.as_deref()).terminal
            }
            None => MAIN_TERMINAL.to_string(),
        };
        ParentReach {
            // Counts an agent that comes back after a daemon restart.
            has_agent: self.agent_here(parent_id, &terminal) != AgentHere::None,
            main_open: self.terminals.is_open(parent_id, &terminal),
        }
    }
}

impl NoticeShells for MainShells {
    fn receiver(&self, task: &Task, recorded: Option<&str>) -> Receiver {
        let Ok(steps) = self.stages.run.steps(task) else {
            return Receiver {
                terminal: MAIN_TERMINAL.to_string(),
                state: task.state,
            };
        };
        let pinned = self.stages.run.pinned(&task.id);
        let agent_there = |terminal: &str| self.agent_here(&task.id, terminal) != AgentHere::None;
        pick_receiver(task, &steps, &pinned, recorded, &agent_there)
    }

    fn agent_here(&self, task_id: &str, terminal: &str) -> AgentHere {
        let run = &self.stages.run;
        let agent = self.open_shells.agent_of(task_id, terminal);
        let paused =
            agent.is_some_and(|agent| run.paused_session(task_id, terminal, &agent).is_some());
        // A held shell has no shell and no agent yet, but its stage starts the agent again
        // (T-0510 M9: a line owed at a restart was recorded as `none`, never typed).
        let comes_back = self.open_shells.is_held(task_id, terminal)
            || self
                .open_shells
                .restoring(task_id)
                .iter()
                .any(|(name, agent)| name == terminal && agent.is_some());
        let runs = run.agent_runs(task_id, terminal);
        // A paste while the agent loads is lost (T-0510 M9).
        let loading = self.terminals.ready_at(task_id, terminal).is_some();
        agent_here(paused, comes_back, runs, loading)
    }

    fn last_typed_at(&self, task_id: &str, terminal: &str) -> Option<u64> {
        self.terminals.last_typed_at(task_id, terminal)
    }

    fn has_draft(&self, task_id: &str, terminal: &str) -> bool {
        self.terminals.has_draft(task_id, terminal)
    }

    fn ready_at(&self, task_id: &str, terminal: &str) -> Option<u64> {
        self.terminals.ready_at(task_id, terminal)
    }

    fn paste(&self, task_id: &str, terminal: &str, line: &str) -> Result<(), String> {
        let pasted = self.terminals.paste(task_id, line, terminal);
        pasted.map_err(|error| error.to_string())
    }

    fn wake(&self, task_id: &str, terminal: &str, line: &str) -> Result<bool, String> {
        let woken = self.stages.run.wake_paused(task_id, terminal, line);
        woken.map_err(|error| error.to_string())
    }

    /// Only for agents whose prompt hook ran in a real session: with a hook that never comes, each
    /// line would be typed twice.
    fn tells_prompts(&self, task_id: &str, terminal: &str) -> bool {
        let agent = self.stages.run.agent_in(task_id, terminal);
        agent.is_some_and(|agent| has_hooks(&agent))
    }

    fn program(&self, task_id: &str, terminal: &str) -> Option<String> {
        let program = self.terminals.foreground(task_id, terminal)?;
        let name = program.rsplit(['/', '\\']).next().unwrap_or(&program);
        (!is_shell(name)).then(|| name.to_string())
    }
}

impl NoticeTasks for TaskService {
    fn task(&self, task_id: &str) -> Option<Task> {
        self.get_task(task_id).ok()
    }

    fn tasks(&self) -> Vec<Task> {
        self.list_tasks(None).unwrap_or_default()
    }

    fn subtasks(&self, task_id: &str) -> Vec<Task> {
        self.subtasks_of(task_id).unwrap_or_default()
    }

    fn events(&self, task_id: &str) -> Vec<StoredEvent> {
        self.list_events(task_id).unwrap_or_default()
    }

    fn record(&self, task_id: &str, kind: &str, payload: Value) -> Result<(), String> {
        // The app reads `updated_at` as the last activity and a finished task's end time.
        let logged = self.record_note(task_id, kind, payload, "system");
        logged.map(|_| ()).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
#[path = "notice_shells_tests.rs"]
mod tests;
