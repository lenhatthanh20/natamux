//! When the pull request of a task needs the user: its checks fail, it conflicts with its base or
//! a reviewer asked for changes, and no agent is at work that may be on it already.

use natamux_proto::stages::catalog::catalog_stage;
use natamux_proto::stages::schema::StageKind;
use natamux_proto::tasks::task::{PullRequestStatus, Task, TaskState};

use super::task_rules::needs_me;

/// No agent is at work on the task, nor about to start. A ready task counts at a release stage, and
/// at any stage when a person works on it in a plain terminal. Any other ready task has an agent
/// that starts next. A task that asks, failed or is blocked needs the user for that, and a draft
/// did not start.
fn at_rest(task: &Task) -> bool {
    let resting = match task.state {
        TaskState::Idle | TaskState::Review | TaskState::Done => true,
        TaskState::Ready => {
            task.without_agent == Some(true)
                || catalog_stage(&task.stage).is_some_and(|stage| stage.kind == StageKind::Release)
        }
        _ => false,
    };
    let running = TaskState::Running.name();
    resting && !task.lanes.values().any(|lane| lane == running)
}

/// The status of the pull request, when it is a reason to look at the task.
pub fn pull_request_need(task: &Task) -> Option<&PullRequestStatus> {
    task.pr.as_ref()?;
    let status = task.pr_status.as_ref()?;
    (!status.problems().is_empty() && at_rest(task)).then_some(status)
}

/// The short reason on the row of the task: "Checks fail", "Conflicts" or "Changes requested".
pub fn pull_request_reason(task: &Task) -> Option<String> {
    let first = pull_request_need(task)?.problems().into_iter().next()?;
    let mut letters = first.chars();
    let capital = letters.next()?.to_uppercase();
    Some(capital.chain(letters).collect())
}

/// The state whose colour marks a task that needs the user: its own, or the one of a question for
/// a pull request. None when the task does not need the user.
pub fn attention_state(task: &Task) -> Option<TaskState> {
    if needs_me(task.state) {
        return Some(task.state);
    }
    pull_request_need(task).map(|_| TaskState::NeedsInput)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn with(state: TaskState, stage: &str, change: impl FnOnce(&mut PullRequestStatus)) -> Task {
        let mut status = PullRequestStatus {
            state: "open".into(),
            checks: "passing".into(),
            ..PullRequestStatus::default()
        };
        change(&mut status);
        Task {
            id: "T-0001".into(),
            state,
            stage: stage.into(),
            pr: Some("https://github.com/o/r/pull/12".into()),
            pr_status: Some(status),
            ..Task::default()
        }
    }

    fn red(state: TaskState, stage: &str) -> Task {
        with(state, stage, |status| status.checks = "failing".into())
    }

    #[test]
    fn names_what_is_wrong_with_the_pull_request() {
        let reason = |change: fn(&mut PullRequestStatus)| {
            pull_request_reason(&with(TaskState::Ready, "release", change))
        };
        assert_eq!(reason(|_| ()), None);
        assert_eq!(
            reason(|status| status.checks = "failing".into()).as_deref(),
            Some("Checks fail")
        );
        assert_eq!(
            reason(|status| status.mergeable = Some("conflicting".into())).as_deref(),
            Some("Conflicts")
        );
        assert_eq!(
            reason(|status| status.review = Some("changes-requested".into())).as_deref(),
            Some("Changes requested")
        );
        // A closed or merged pull request asks for nothing.
        for state in ["merged", "closed"] {
            let mut task = red(TaskState::Done, "release");
            if let Some(status) = task.pr_status.as_mut() {
                status.state = state.into();
            }
            assert_eq!(pull_request_need(&task), None, "{state}");
        }
    }

    #[test]
    fn needs_the_user_only_while_no_agent_is_at_work() {
        let cases = [
            (TaskState::Idle, "implement", true),
            (TaskState::Review, "manual-review", true),
            (TaskState::Done, "release", true),
            (TaskState::Ready, "release", true),
            // The agent of the stage starts next.
            (TaskState::Ready, "implement", false),
            (TaskState::Running, "implement", false),
            (TaskState::Draft, "implement", false),
            (TaskState::Failed, "implement", false),
            (TaskState::Cancelled, "implement", false),
        ];
        for (state, stage, expected) in cases {
            let need = pull_request_need(&red(state, stage)).is_some();
            assert_eq!(need, expected, "{state:?} at {stage}");
        }
        // A plain terminal: no agent starts, and the task stays ready while a person works on it.
        let mut plain = red(TaskState::Ready, "implement");
        plain.without_agent = Some(true);
        assert!(pull_request_need(&plain).is_some());
        let mut group = red(TaskState::Review, "build");
        group.lanes.insert("test-spec".into(), json!("review"));
        group.lanes.insert("implement".into(), json!("running"));
        assert_eq!(pull_request_need(&group), None);
    }

    #[test]
    fn marks_a_pull_request_in_the_colour_of_a_question_and_a_wait_in_its_own() {
        let ready = red(TaskState::Ready, "release");
        assert_eq!(attention_state(&ready), Some(TaskState::NeedsInput));
        let review = red(TaskState::Review, "release");
        assert_eq!(attention_state(&review), Some(TaskState::Review));
        assert_eq!(attention_state(&red(TaskState::Running, "release")), None);
    }
}
