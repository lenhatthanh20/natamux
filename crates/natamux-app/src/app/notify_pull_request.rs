//! What rings after a new task list: the rings of `notify_rules`, then the pull requests that
//! started to need the user. One ring per commit.

use std::borrow::Borrow;

use natamux_proto::projects::repo::Repo;
use natamux_proto::tasks::task::Task;

use super::notify_rules::{Notification, Ring, States, place_of, rings_with, told_commit};
use crate::tasks::pull_request_need::pull_request_need;
use crate::tasks::task_changes::task_of;
use crate::workspaces::finished_rules::pull_request_name;

/// `rings_with`, and the pull requests. A task that rings already does not ring twice: its row
/// names the pull request too.
pub fn all_rings<'a, T: Borrow<Task>>(
    previous: &States,
    tasks: &[T],
    repos: &[Repo],
    results: bool,
    find: impl Fn(&str) -> Option<&'a Task>,
) -> Vec<Ring> {
    let mut ring = rings_with(previous, tasks, repos, results, find);
    let more: Vec<Ring> = tasks
        .iter()
        .map(task_of)
        .filter(|task| !ring.iter().any(|one| one.task_id == task.id))
        .filter_map(|task| pull_request_ring(previous, task, repos))
        .collect();
    ring.extend(more);
    ring
}

/// "Pull request #12: checks fail, conflicts". None for a task seen for the first time, and for a
/// commit the user was told of.
fn pull_request_ring(previous: &States, task: &Task, repos: &[Repo]) -> Option<Ring> {
    let before = previous.get(&task.id)?;
    let problems = pull_request_need(task)?.problems().join(", ");
    if before.pull_request == told_commit(task) {
        return None;
    }
    let name = pull_request_name(task.pr.as_deref()?);
    Some(Ring {
        task_id: task.id.clone(),
        stage: None,
        state: task.state,
        note: Notification {
            title: task.title.clone(),
            body: format!("{name}: {problems}\n{}", place_of(task, repos)),
        },
    })
}

#[cfg(test)]
mod tests {
    use natamux_proto::tasks::task::{PullRequestStatus, TaskState};

    use super::*;
    use crate::app::notify_rules::{look_at_all, look_at_one, states_by_id, unread_count};

    fn at(state: TaskState, checks: &str, head: &str) -> Task {
        Task {
            id: "T-0001".into(),
            title: "Fix it".into(),
            state,
            stage: "release".into(),
            pr: Some("https://github.com/o/r/pull/12".into()),
            pr_status: Some(PullRequestStatus {
                state: "open".into(),
                checks: checks.into(),
                head: Some(head.into()),
                ..PullRequestStatus::default()
            }),
            ..Task::default()
        }
    }

    fn bodies(ring: &[Ring]) -> Vec<&str> {
        ring.iter().map(|one| one.note.body.as_str()).collect()
    }

    /// The bodies that ring when the task goes through `steps`, one look at a time.
    fn walk(steps: &[Task], whole: bool) -> Vec<String> {
        let mut previous = Some(states_by_id(&steps[..1]));
        let mut rang = Vec::new();
        for task in &steps[1..] {
            let one = std::slice::from_ref(task);
            let before = if whole {
                look_at_all(&mut previous, one).unwrap()
            } else {
                look_at_one(previous.as_mut().unwrap(), task)
            };
            let ring = all_rings(&before, one, &[], false, |_| None);
            rang.extend(bodies(&ring).into_iter().map(str::to_owned));
        }
        rang
    }

    #[test]
    fn rings_once_per_commit_also_when_a_check_fails_again() {
        let ready = TaskState::Ready;
        let steps = [
            at(ready, "pending", "a"),
            at(ready, "failing", "a"),
            // Run again on the same commit: no second ring.
            at(ready, "pending", "a"),
            at(ready, "failing", "a"),
            at(ready, "pending", "b"),
            at(ready, "failing", "b"),
        ];
        let once = "Pull request #12: checks fail\nT-0001";
        assert_eq!(walk(&steps, false), [once, once]);
        assert_eq!(walk(&steps, true), [once, once]);
    }

    #[test]
    fn rings_after_the_agent_ends_and_not_while_it_works() {
        let mut stopped = at(TaskState::Ready, "failing", "a");
        if let Some(status) = stopped.pr_status.as_mut() {
            status.mergeable = Some("conflicting".into());
        }
        let steps = [
            at(TaskState::Running, "pending", "a"),
            at(TaskState::Running, "failing", "a"),
            stopped,
        ];
        assert_eq!(
            walk(&steps, false),
            ["Pull request #12: checks fail, conflicts\nT-0001"]
        );
    }

    #[test]
    fn a_task_that_rings_for_itself_does_not_ring_for_its_pull_request_too() {
        let steps = [
            at(TaskState::Running, "failing", "a"),
            at(TaskState::Idle, "failing", "a"),
            at(TaskState::Idle, "failing", "a"),
        ];
        assert_eq!(
            walk(&steps, false),
            ["Finished its turn at Release\nT-0001"]
        );
    }

    #[test]
    fn a_done_subtask_with_no_ring_of_its_own_still_rings_for_its_pull_request() {
        let parent = Task {
            id: "T-0002".into(),
            state: TaskState::Running,
            agent: Some("claude-code".into()),
            ..Task::default()
        };
        let subtask = |state, checks| Task {
            parent_id: Some("T-0002".into()),
            ..at(state, checks, "a")
        };
        let before = states_by_id(&[subtask(TaskState::Running, "pending")]);
        let now = [subtask(TaskState::Done, "failing")];
        let ring = all_rings(&before, &now, &[], false, |_| Some(&parent));
        assert_eq!(bodies(&ring), ["Pull request #12: checks fail\nT-0001"]);
    }

    #[test]
    fn the_command_gets_the_state_of_the_task_and_what_is_wrong() {
        let green = [at(TaskState::Ready, "passing", "a")];
        let red = [at(TaskState::Ready, "failing", "a")];
        let ring = all_rings(&states_by_id(&green), &red, &[], false, |_| None);
        assert_eq!(ring.len(), 1);
        assert_eq!(ring[0].state, TaskState::Ready);
        assert_eq!(ring[0].reason(), "Pull request #12: checks fail");
    }

    #[test]
    fn is_silent_for_a_task_seen_for_the_first_time() {
        let red = [at(TaskState::Ready, "failing", "a")];
        assert!(all_rings(&States::new(), &red, &[], false, |_| None).is_empty());
        assert_eq!(look_at_all(&mut None, &red), None);
    }

    #[test]
    fn the_dock_counts_an_idle_task_with_a_red_pull_request_once() {
        // It is in the needs-you count already.
        let red = at(TaskState::Idle, "failing", "a");
        let green = at(TaskState::Idle, "passing", "a");
        let seen = [("T-0001".to_owned(), TaskState::Running)];
        assert_eq!(unread_count(&[red], &seen, &[]), 0);
        assert_eq!(unread_count(&[green], &seen, &[]), 1);
    }
}
