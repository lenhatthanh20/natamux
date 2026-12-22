//! An agent that ended after it was up: whether its exit code is an error, and the stage it
//! leaves with no agent.

use natamux_core::stages::terminal_lane::{pinned_terminals_of, runs_a_command, stage_of_terminal};
use natamux_proto::tasks::task::TaskState;
use natamux_stages::actions::lane_state;
use serde_json::Value;

use crate::stages::run::step_in;
use crate::tasks::service::TaskService;

/// Someone stopped the agent: SIGHUP, SIGINT (Ctrl+C) and SIGTERM as a shell gives them, and
/// Ctrl+C on Windows.
const STOPPED_CODES: [i64; 4] = [129, 130, 143, -1_073_741_510];

/// The states an agent of a stage can fail in.
const AT_WORK: [TaskState; 3] = [TaskState::Running, TaskState::Idle, TaskState::NeedsInput];

/// The events of a stage that tell whether its agent still has work to do.
const WORK_EVENTS: [&str; 5] = [
    "stage.started",
    // A prompt typed to a stage that is ready again, with no start by Natamux.
    "agent.started",
    "stage.reported",
    "stage.check-failed",
    "agent.resumed",
];

pub(super) fn is_error(code: i64) -> bool {
    code != 0 && !STOPPED_CODES.contains(&code)
}

/// The stage at work in the terminal. None for a shell that no stage of the current step uses,
/// and for a stage whose agent ran `natamux done`: its checks go on without the agent.
pub(super) fn stage_left(tasks: &TaskService, task_id: &str, terminal: &str) -> Option<String> {
    let task = tasks.get_task(task_id).ok()?;
    let steps = tasks.steps_of(&task).ok()?;
    let step = step_in(&task, &steps).ok()?;
    let starts = tasks.stage_starts(task_id).ok()?;
    let pinned = pinned_terminals_of(starts.iter().map(|stored| (stored.accepted, &stored.event)));
    let stage = stage_of_terminal(&steps, &step, terminal, &pinned)
        .filter(|stage| !runs_a_command(stage))?;
    if !AT_WORK.contains(&lane_state(&task, &step, &stage.id)) {
        return None;
    }
    let events = tasks.list_events(task_id).ok()?;
    let last = events.iter().rev().find(|stored| {
        let event = &stored.event;
        stored.accepted
            && WORK_EVENTS.contains(&event.kind.as_str())
            && event.payload.get("stage").and_then(Value::as_str) == Some(stage.id.as_str())
    });
    let reported = last.is_some_and(|stored| stored.event.kind == "stage.reported");
    (!reported).then_some(stage.id)
}
