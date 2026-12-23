//! What the daemon itself tells of a lane whose agent does not work: one event with the facts, then
//! a question to the owner. A question moves the lane to needs input, never to failed, so a person
//! who stopped the agent is no failure. The parent of a subtask hears it as any other question.

use natamux_proto::tasks::task::TaskState;
use natamux_stages::actions::{INTERRUPTED, lane_state};
use serde_json::{Value, json};

use crate::stages::run::step_in;
use crate::tasks::service::TaskService;

/// The agent of a lane ended, or never came up.
pub const GONE: &str = "agent.gone";
/// The agent of a lane sent no hook since its start.
pub const UNCONFIRMED: &str = "agent.unconfirmed";
/// The agent of a lane did not come back after a restart.
pub const RESUME_FAILED: &str = "agent.resume-failed";
/// Natamux cannot start the agent of a lane again.
pub const NOT_RESTORED: &str = "agent.not-restored";
/// No agent started in a lane, because the setup script of its worktree failed. Only a reason: the
/// event with the facts is a `workspace.warning`.
pub const SETUP_FAILED: &str = "setup-failed";
/// No agent started in a lane yet, because the setup script still runs. Only a reason too.
pub const SETUP_SLOW: &str = "setup-slow";

/// The agent of a lane runs, and the prompt of its stage could not be typed to it. Only a reason:
/// the question has the text.
pub const PROMPT_NOT_SENT: &str = "prompt-not-sent";

/// Whether an `agent.asked` with this reason came from the daemon. The agent never asked it, so
/// any later hook of the agent ends the wait.
pub(super) fn is_lane_report(reason: &str) -> bool {
    let reasons = [
        GONE,
        UNCONFIRMED,
        RESUME_FAILED,
        NOT_RESTORED,
        INTERRUPTED,
        SETUP_FAILED,
        SETUP_SLOW,
        PROMPT_NOT_SENT,
    ];
    reasons.contains(&reason)
}

/// The state of a stage of the task's current step.
pub(super) fn state_of_lane(tasks: &TaskService, task_id: &str, stage: &str) -> Option<TaskState> {
    let task = tasks.get_task(task_id).ok()?;
    let steps = tasks.steps_of(&task).ok()?;
    let step = step_in(&task, &steps).ok()?;
    Some(lane_state(&task, &step, stage))
}

/// Records the event `kind` with `facts`, then asks the owner with `message` when the lane counts
/// as at work. A lane that waits already keeps its own question, and one in review stays there.
pub fn report_lane(
    tasks: &TaskService,
    task_id: &str,
    (stage, terminal): (&str, &str),
    kind: &str,
    facts: Value,
    message: &str,
) {
    let mut payload = json!({ "stage": stage, "terminal": terminal });
    if let (Some(all), Value::Object(facts)) = (payload.as_object_mut(), facts) {
        all.extend(facts.into_iter().filter(|(_, fact)| !fact.is_null()));
    }
    if let Err(error) = tasks.record_event(task_id, kind, payload, "system") {
        eprintln!("Could not record {kind} of {task_id}: {error}");
    }
    let state = state_of_lane(tasks, task_id, stage);
    if !matches!(state, Some(TaskState::Running | TaskState::Idle)) {
        return;
    }
    let asked = json!({
        "source": "system",
        "type": "agent.asked",
        "payload": {
            "reason": kind,
            "message": message,
            "stage": stage,
            "terminal": terminal,
        },
    });
    if let Err(error) = tasks.apply_event(task_id, Some(&asked)) {
        eprintln!("Could not ask the owner about {task_id}: {error}");
    }
}
