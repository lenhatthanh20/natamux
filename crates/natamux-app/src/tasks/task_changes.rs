//! Live changes to the task list (`sortByRecent`, `upsertTask`, `applyTaskChanges` in `packages/
//! web/src/lib/tasks.ts`).

// Ported with their tests (spec D11). Only the upsert is used: the feed sends one task per event.
#![cfg_attr(not(test), allow(dead_code))]

use std::borrow::Borrow;

use natamux_proto::tasks::task::Task;
use serde_json::Value;

/// The toast of an event of the user that the daemon refused. The Resume of a whole task names no
/// stage, so it fits none when more than one stage of a group waits, as after a restart that cut
/// them all.
pub fn refused_text(kind: &str, task: &Task) -> String {
    let id = &task.id;
    let waits = |state: &&Value| {
        matches!(
            state.as_str(),
            Some("idle" | "needs-input" | "review" | "failed")
        )
    };
    if kind == "agent.resumed" && task.lanes.values().filter(waits).count() > 1 {
        return format!("More than one stage of {id} waits. Click Resume on each stage card.");
    }
    let state = task.state.name();
    format!("The daemon did not accept that change. {id} stays {state}.")
}

fn by_recent(a: &Task, b: &Task) -> std::cmp::Ordering {
    b.updated_at
        .cmp(&a.updated_at)
        .then_with(|| a.id.cmp(&b.id))
}

pub fn sort_by_recent(tasks: &[Task]) -> Vec<Task> {
    let mut sorted = tasks.to_vec();
    sorted.sort_by(by_recent);
    sorted
}

/// A late answer must not replace what the live feed already brought: keep the task that was
/// updated last. The same time counts as newer, so the answer of an edit still shows. The list
/// is newest first, so the task goes into its place without a full sort.
pub fn upsert_task(tasks: &[Task], task: Task) -> Vec<Task> {
    let mut next = tasks.to_vec();
    upsert_task_in(&mut next, task);
    next
}

/// `upsert_task` in place: the feed applies one task per event, and a copy of the whole list
/// each time cost more than the rest of the event (T-0223). The list holds its tasks by value
/// or shared. False: the task held is newer, and the list stays as it is.
pub fn upsert_task_in<T: Borrow<Task>>(tasks: &mut Vec<T>, task: T) -> bool {
    let new = task_of(&task);
    let held = tasks.iter().position(|known| task_of(known).id == new.id);
    if let Some(at) = held {
        if task_of(&tasks[at]).updated_at > new.updated_at {
            return false;
        }
        tasks.remove(at);
    }
    let at = tasks
        .iter()
        .position(|existing| by_recent(new, task_of(existing)).is_lt())
        .unwrap_or(tasks.len());
    tasks.insert(at, task);
    true
}

/// The task of a list that holds its tasks by value, borrowed or shared.
pub fn task_of<T: Borrow<Task>>(held: &T) -> &Task {
    <T as Borrow<Task>>::borrow(held)
}

/// A change from the live feed: a task that changed, or the id of one that was deleted.
#[derive(Clone, Debug, PartialEq)]
pub enum TaskChange {
    Changed(Box<Task>),
    Deleted(String),
}

/// The changes in the order they came.
pub fn apply_task_changes(tasks: &[Task], changes: Vec<TaskChange>) -> Vec<Task> {
    changes
        .into_iter()
        .fold(tasks.to_vec(), |list, change| match change {
            TaskChange::Deleted(id) => list.into_iter().filter(|task| task.id != id).collect(),
            TaskChange::Changed(task) => upsert_task(&list, *task),
        })
}

#[cfg(test)]
mod tests {
    use natamux_proto::tasks::task::TaskState;

    use super::*;

    fn make(overrides: impl FnOnce(&mut Task)) -> Task {
        let mut task = Task {
            id: "T-0001".into(),
            title: "Example".into(),
            state: TaskState::Draft,
            stage: "implement".into(),
            created_at: "2026-10-08T09:00:00.000Z".into(),
            updated_at: "2026-10-08T09:00:00.000Z".into(),
            ..Task::default()
        };
        overrides(&mut task);
        task
    }

    fn ids(tasks: &[Task]) -> Vec<&str> {
        tasks.iter().map(|task| task.id.as_str()).collect()
    }

    fn with(id: &str, state: TaskState, updated_at: &str) -> Task {
        make(|task| {
            task.id = id.into();
            task.state = state;
            task.updated_at = updated_at.into();
        })
    }

    #[test]
    fn puts_the_most_recently_updated_task_first() {
        let older = with("T-0001", TaskState::Draft, "2026-10-08T09:00:00.000Z");
        let newer = with("T-0002", TaskState::Draft, "2026-10-08T10:00:00.000Z");
        assert_eq!(ids(&sort_by_recent(&[older, newer])), ["T-0002", "T-0001"]);
    }

    #[test]
    fn replaces_a_task_that_is_already_in_the_list() {
        let before = make(|t| t.title = "Old".into());
        let result = upsert_task(&[before], make(|t| t.title = "New".into()));
        assert_eq!(
            result.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
            ["New"]
        );
    }

    #[test]
    fn keeps_the_task_that_was_updated_last() {
        let live = make(|t| {
            t.title = "Live".into();
            t.updated_at = "2026-10-08T10:00:00.000Z".into();
        });
        let late = make(|t| {
            t.title = "Late answer".into();
            t.updated_at = "2026-10-08T09:00:00.000Z".into();
        });
        let titles = |list: Vec<Task>| list.into_iter().map(|t| t.title).collect::<Vec<_>>();
        assert_eq!(
            titles(upsert_task(std::slice::from_ref(&live), late.clone())),
            ["Live"]
        );
        assert_eq!(titles(upsert_task(&[late], live)), ["Live"]);
    }

    #[test]
    fn a_refused_resume_of_two_waiting_stages_says_where_to_resume_them() {
        let lanes = |implement: &str| {
            let lanes = serde_json::json!({ "test-spec": "needs-input", "implement": implement });
            make(|t| {
                t.state = TaskState::NeedsInput;
                t.lanes = lanes.as_object().cloned().unwrap_or_default();
            })
        };
        assert_eq!(
            refused_text("agent.resumed", &lanes("idle")),
            "More than one stage of T-0001 waits. Click Resume on each stage card."
        );
        let plain = "The daemon did not accept that change. T-0001 stays needs-input.";
        assert_eq!(refused_text("agent.resumed", &lanes("running")), plain);
        assert_eq!(refused_text("task.blocked", &lanes("idle")), plain);
    }

    #[test]
    fn adds_a_task_that_is_new() {
        let result = upsert_task(&[make(|_| {})], make(|t| t.id = "T-0002".into()));
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn puts_a_changed_task_where_a_full_sort_would_and_keeps_the_other_tasks_as_they_are() {
        let at = |minute: u32| format!("2026-10-08T09:0{minute}:00.000Z");
        let task = |id: &str, minute: u32| with(id, TaskState::Draft, &at(minute));
        let tasks = sort_by_recent(&[
            task("T-0001", 1),
            task("T-0002", 2),
            task("T-0003", 3),
            task("T-0004", 3),
        ]);
        let mut same_time = task("T-0004", 3);
        same_time.title = "Same time".into();
        for change in [
            task("T-0001", 9),
            same_time,
            task("T-0005", 2),
            task("T-0000", 0),
        ] {
            let result = upsert_task(&tasks, change.clone());
            let mut rest: Vec<Task> = tasks
                .iter()
                .filter(|t| t.id != change.id)
                .cloned()
                .collect();
            rest.push(change);
            assert_eq!(result, sort_by_recent(&rest));
            assert_eq!(result.iter().find(|t| t.id == "T-0002"), tasks.get(2));
        }
    }

    #[test]
    fn applies_live_changes_in_the_order_they_came_deletions_too() {
        let first = with("T-0001", TaskState::Draft, "2026-10-08T09:00:00.000Z");
        let changed = Task {
            title: "Changed".into(),
            updated_at: "2026-10-08T10:00:00.000Z".into(),
            ..first.clone()
        };
        let added = with("T-0002", TaskState::Draft, "2026-10-08T11:00:00.000Z");
        let result = apply_task_changes(
            std::slice::from_ref(&first),
            vec![
                TaskChange::Changed(Box::new(changed.clone())),
                TaskChange::Changed(Box::new(added)),
                TaskChange::Deleted("T-0001".into()),
            ],
        );
        assert_eq!(ids(&result), ["T-0002"]);
        let readded = apply_task_changes(
            &[first],
            vec![
                TaskChange::Deleted("T-0001".into()),
                TaskChange::Changed(Box::new(changed)),
            ],
        );
        assert_eq!(readded[0].title, "Changed");
    }
}
