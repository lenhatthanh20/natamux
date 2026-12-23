//! What an agent does next, in the answer of a delegation command (docs/design-delegation.md,
//! 6.1): each text once, printed as text and as the `next` field of `--json`.

use natamux_proto::tasks::task::{Task, TaskState};
use serde::Serialize;
use serde_json::Value;

/// After `task create --start` in the parent's terminal. Not "end your turn" alone: the agent may
/// have more subtasks to start.
pub const START_NEXT: &str =
    "After your last start, end your turn; notices and questions come to this terminal.";

pub const REPLY_NEXT: &str = "Sent; typed at its next idle.";

/// After `reply --to-owner`.
pub const PASSED_ON_NEXT: &str =
    "The subtask gets the answer; do not ask the question again yourself.";

/// `task tell`, after the ids it is queued for.
pub const QUEUED_NEXT: &str = "Typed at the next idle of its agent.";

/// `task back`.
pub const BACK_NEXT: &str = "A notice comes when it is done again.";

/// `ids`: who gets the text, such as `T-0002, T-0003`.
pub fn queued_next(ids: &str) -> String {
    format!("Queued for {ids}. {QUEUED_NEXT}")
}

/// `task create --start` with an agent token that may not start a subtask: nothing is made.
pub const START_REFUSED: &str = "Strict mode does not let this agent start a subtask, so nothing was made. Ask the owner to grant subtask.start, or create without --start.";

/// A subtask made in the terminal of its parent.
pub fn made_next(id: &str) -> String {
    format!(
        "Notices for {id} come to this terminal. \
         Run natamux done only after your subtasks are done or cancelled."
    )
}

/// `reason`: the daemon's "T-0003 waits for T-0002 to be done".
pub fn waits_next(reason: &str) -> String {
    format!("{reason}. It starts by itself then.")
}

/// What a start, or its prompt, waits for, as the answer of the daemon says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartWait {
    /// The setup script of the workspace it made.
    Setup,
    /// `agents.maxRunningAgents`.
    Slot,
    /// An agent runs in the task already: only the prompt waits, for its next idle.
    Prompt,
    /// As `Prompt`, but the agent is new: this start made the workspace, or the picked agent took
    /// the place of another one. It began with the stage.
    FirstPrompt,
}

impl StartWait {
    pub fn of_answer(answer: Option<&Value>) -> Option<StartWait> {
        let says = |name: &str| {
            let said = answer.and_then(|answer| answer.get(name));
            said == Some(&Value::Bool(true))
        };
        if says("waitsForSetup") {
            return Some(StartWait::Setup);
        }
        if says("waitsForSlot") {
            return Some(StartWait::Slot);
        }
        if says("queued") && says("started") {
            return Some(StartWait::FirstPrompt);
        }
        says("queued").then_some(StartWait::Prompt)
    }

    pub fn next(self, agent: &str, id: &str) -> String {
        let when = match self {
            StartWait::Setup => "the setup script is done",
            StartWait::Slot => "fewer agents work (agents.maxRunningAgents)",
            StartWait::Prompt => return queued_next(id),
            StartWait::FirstPrompt => {
                return format!(
                    "Started {agent} in the terminal of {id}. Your prompt is typed at its next \
                     idle."
                );
            }
        };
        format!("{agent} starts in the terminal of {id} when {when}.")
    }
}

/// `--key` gave back a subtask that has a workspace, so an earlier call reached its start.
pub fn made_before_next(task: &Task) -> String {
    let (id, state) = (&task.id, task.state.name());
    if task.state == TaskState::Ready && !task.depends_on.is_empty() {
        return format!(
            "{id} was made before with this key. It starts by itself once the tasks it depends \
             on are done."
        );
    }
    format!(
        "{id} was made before with this key and is {state}. If no agent works on it, start one \
         with natamux agent start {id}."
    )
}

/// The JSON of `task create`: the task, and `next` when there is something to say.
#[derive(Serialize)]
pub struct Receipt<'a> {
    #[serde(flatten)]
    pub task: &'a Task,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<&'a str>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_text_says_what_to_do_next() {
        assert!(START_NEXT.contains("end your turn"));
        assert_eq!(REPLY_NEXT, "Sent; typed at its next idle.");
        assert!(START_REFUSED.contains("subtask.start"));
        assert!(START_REFUSED.contains("without --start"));
        assert_eq!(
            made_next("T-0002"),
            "Notices for T-0002 come to this terminal. \
             Run natamux done only after your subtasks are done or cancelled."
        );
        assert_eq!(
            waits_next("T-0003 waits for T-0002 to be done"),
            "T-0003 waits for T-0002 to be done. It starts by itself then."
        );
        let task = Task {
            id: "T-0002".into(),
            state: TaskState::Running,
            ..Task::default()
        };
        assert_eq!(
            made_before_next(&task),
            "T-0002 was made before with this key and is running. If no agent works on it, start \
             one with natamux agent start T-0002."
        );
        // A start by hand would be refused: the tasks it depends on hold it.
        let held = Task {
            state: TaskState::Ready,
            depends_on: vec!["T-0001".into()],
            ..task
        };
        let next = made_before_next(&held);
        assert!(next.contains("starts by itself"), "{next}");
        assert!(!next.contains("agent start"), "{next}");
    }

    #[test]
    fn a_receipt_is_the_task_with_next_only_when_there_is_one() {
        let task = Task {
            id: "T-0002".into(),
            ..Task::default()
        };
        let plain = serde_json::to_value(Receipt {
            task: &task,
            next: None,
        });
        assert_eq!(plain.unwrap(), serde_json::to_value(&task).unwrap());
        let next = serde_json::to_value(Receipt {
            task: &task,
            next: Some(REPLY_NEXT),
        });
        let next = next.unwrap();
        assert_eq!(next["next"], REPLY_NEXT);
        assert_eq!(next["id"], "T-0002");
    }
}
