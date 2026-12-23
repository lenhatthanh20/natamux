//! `waitingOn`, `openSubtasks`, `waitsFor` and `makesCycle`, and the texts about waiting.

use std::collections::{HashMap, HashSet};

use natamux_proto::tasks::task::{Task, TaskState};

/// The tasks this task waits for: those it depends on that are not done, but not one that it
/// started with (`Task::held_by`). A task that does not exist (any more) is not waited for.
pub fn waiting_on(task: &Task, all: &[Task]) -> Vec<String> {
    // The last task with that id wins, as in a JS Map.
    waiting_on_by(task, |id| {
        all.iter().rfind(|other| other.id == id).map(|t| t.state)
    })
}

/// `waiting_on` with a lookup of a task's state by id, for a caller that keeps tasks by id.
pub fn waiting_on_by(task: &Task, state_of: impl Fn(&str) -> Option<TaskState>) -> Vec<String> {
    task.held_by()
        .filter(|id| state_of(id).is_some_and(|state| state != TaskState::Done))
        .cloned()
        .collect()
}

/// A dependency as a waiting text names it. None: it is done, so it is not waited for.
pub fn waited_name(id: &str, state: TaskState) -> Option<String> {
    match state {
        TaskState::Done => None,
        TaskState::Cancelled => Some(format!("{id}{WAS_CANCELLED}")),
        _ => Some(id.to_owned()),
    }
}

const WAS_CANCELLED: &str = " (was cancelled)";

/// "Waits for T-2, T-3 to be done", from the names of `waited_name`. None: nothing is waited for.
/// A cancelled task is never done, so with one the text does not say "to be done".
pub fn waits_sentence(names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let cancelled = names.iter().any(|name| name.ends_with(WAS_CANCELLED));
    let end = if cancelled { "" } else { " to be done" };
    Some(format!("Waits for {}{end}", names.join(", ")))
}

/// What a task waits for when `agents.maxRunningAgents` holds it, after "waits for ".
pub const SLOT_NAME: &str = "a free agent slot";

/// What holds a task: the tasks of `names`, else a free agent slot. None: nothing.
pub fn waits_text(task: &Task, names: &[String]) -> Option<String> {
    let slot = || {
        task.waits_for_slot()
            .then(|| format!("Waits for {SLOT_NAME}"))
    };
    waits_sentence(names).or_else(slot)
}

/// What to say when `id` is cancelled, about the open tasks that depend on it. One that did not
/// start never does, as a cancelled task is never done. One that started must not be cancelled for
/// this: its work would be lost. None: no open task depends on it.
pub fn stuck_note<'a>(id: &str, tasks: impl IntoIterator<Item = &'a Task>) -> Option<String> {
    let has = |ids: &[String]| ids.iter().any(|on| on == id);
    let (started, stuck): (Vec<&Task>, Vec<&Task>) = tasks
        .into_iter()
        .filter(|task| !task.state.is_finished() && has(&task.depends_on))
        .partition(|task| {
            has(&task.started_with) || !matches!(task.state, TaskState::Draft | TaskState::Ready)
        });
    let names = |tasks: &[&Task]| {
        let ids: Vec<&str> = tasks.iter().map(|task| task.id.as_str()).collect();
        ids.join(", ")
    };
    let mut notes = Vec::new();
    if !stuck.is_empty() {
        let (waits, them) = match stuck.len() {
            1 => ("waits", "it"),
            _ => ("wait", "them"),
        };
        notes.push(format!(
            "{} {waits} for {id} and will not start: cancel {them} and create {them} again \
             without {id}.",
            names(&stuck)
        ));
    }
    if !started.is_empty() {
        let (goes, it_has) = match started.len() {
            1 => ("goes", "it has"),
            _ => ("go", "they have"),
        };
        notes.push(format!(
            "{} already started and {goes} on with the commits {it_has} of {id}.",
            names(&started)
        ));
    }
    (!notes.is_empty()).then(|| notes.join(" "))
}

/// The subtasks of this task that are not finished. Its next stage waits for them, as their work
/// is merged into its branch.
pub fn open_subtasks(task: &Task, all: &[Task]) -> Vec<String> {
    let children = all
        .iter()
        .filter(|other| other.parent_id.as_deref() == Some(task.id.as_str()));
    open_of(children)
}

/// `open_subtasks` of the subtasks of a task, for a caller that keeps them by parent.
pub fn open_of<'a>(children: impl IntoIterator<Item = &'a Task>) -> Vec<String> {
    children
        .into_iter()
        .filter(|other| other.state != TaskState::Done && other.state != TaskState::Cancelled)
        .map(|other| other.id.clone())
        .collect()
}

/// What people see the task wait for: its dependencies, and its open subtasks while a stage has
/// not started. A stage that already runs is not stopped by a new subtask.
pub fn waits_for(task: &Task, all: &[Task]) -> Vec<String> {
    let not_started = matches!(task.state, TaskState::Ready | TaskState::Draft);
    let mut waits = waiting_on(task, all);
    if not_started {
        waits.extend(open_subtasks(task, all));
    }
    waits
}

/// True when `task_id` depending on `depends_on` would make a loop: one of them already depends,
/// directly or through others, on `task_id`. `tasks`: each task's id and dependencies.
pub fn makes_cycle(task_id: &str, depends_on: &[String], tasks: &[(String, Vec<String>)]) -> bool {
    let edges: HashMap<&str, &Vec<String>> =
        tasks.iter().map(|(id, deps)| (id.as_str(), deps)).collect();
    let mut seen = HashSet::new();
    let mut stack: Vec<&str> = depends_on.iter().map(String::as_str).collect();
    while let Some(id) = stack.pop() {
        if id == task_id {
            return true;
        }
        if !seen.insert(id) {
            continue;
        }
        if let Some(next) = edges.get(id) {
            stack.extend(next.iter().map(String::as_str));
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(id: &str, state: TaskState, parent: Option<&str>, depends_on: &[&str]) -> Task {
        Task {
            id: id.into(),
            state,
            parent_id: parent.map(Into::into),
            depends_on: depends_on.iter().map(|d| d.to_string()).collect(),
            ..Task::default()
        }
    }

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn lists_the_dependencies_that_are_not_done() {
        let all = [
            task("T-0001", TaskState::Done, None, &[]),
            task("T-0002", TaskState::Running, None, &[]),
            task("T-0003", TaskState::Cancelled, None, &[]),
        ];
        let waiting = task(
            "T-0010",
            TaskState::Ready,
            None,
            &["T-0001", "T-0002", "T-0003", "T-0099"],
        );
        assert_eq!(waiting_on(&waiting, &all), ids(&["T-0002", "T-0003"]));
        assert!(waiting_on(&task("T-0011", TaskState::Ready, None, &[]), &all).is_empty());
    }

    fn family() -> Vec<Task> {
        vec![
            task("T-0001", TaskState::Ready, None, &[]),
            task("T-0002", TaskState::Running, Some("T-0001"), &[]),
            task("T-0003", TaskState::Done, Some("T-0001"), &[]),
            task("T-0004", TaskState::Cancelled, Some("T-0001"), &[]),
            task("T-0005", TaskState::Draft, Some("T-0001"), &[]),
            task("T-0006", TaskState::Draft, Some("T-0009"), &[]),
        ]
    }

    #[test]
    fn lists_the_subtasks_that_are_not_done_or_cancelled() {
        let all = family();
        assert_eq!(open_subtasks(&all[0], &all), ids(&["T-0002", "T-0005"]));
        assert!(open_subtasks(&all[1], &all).is_empty());
    }

    #[test]
    fn says_that_a_dependency_was_cancelled_and_promises_nothing() {
        let names = |list: &[(&str, TaskState)]| -> Vec<String> {
            let named = list.iter().map(|(id, state)| waited_name(id, *state));
            named.flatten().collect()
        };
        assert_eq!(waits_sentence(&[]), None);
        let open = names(&[("T-1", TaskState::Done), ("T-2", TaskState::Running)]);
        assert_eq!(
            waits_sentence(&open).as_deref(),
            Some("Waits for T-2 to be done")
        );
        let stuck = names(&[("T-2", TaskState::Failed), ("T-3", TaskState::Cancelled)]);
        assert_eq!(
            waits_sentence(&stuck).as_deref(),
            Some("Waits for T-2, T-3 (was cancelled)")
        );
    }

    #[test]
    fn says_that_a_ready_task_waits_for_a_slot_when_no_task_holds_it() {
        let mut held = Task {
            stage: "implement".into(),
            slot_stages: vec!["implement".into()],
            workspace: Some("/w".into()),
            ..task("T-0002", TaskState::Ready, None, &[])
        };
        assert_eq!(
            waits_text(&held, &[]).as_deref(),
            Some("Waits for a free agent slot")
        );
        assert_eq!(
            waits_text(&held, &ids(&["T-0001"])).as_deref(),
            Some("Waits for T-0001 to be done")
        );
        held.slot_stages.clear();
        assert_eq!(waits_text(&held, &[]), None);
    }

    #[test]
    fn names_the_open_tasks_that_depend_on_a_cancelled_one() {
        let mut all = vec![
            task("T-0002", TaskState::Ready, None, &["T-0001"]),
            task("T-0003", TaskState::Done, None, &["T-0001"]),
            task("T-0004", TaskState::Cancelled, None, &["T-0001"]),
            task("T-0005", TaskState::Ready, None, &["T-0002"]),
        ];
        assert_eq!(
            stuck_note("T-0001", &all).as_deref(),
            Some(
                "T-0002 waits for T-0001 and will not start: cancel it and create it again \
                 without T-0001."
            )
        );
        all.push(task("T-0006", TaskState::Draft, None, &["T-0001"]));
        assert_eq!(
            stuck_note("T-0001", &all).as_deref(),
            Some(
                "T-0002, T-0006 wait for T-0001 and will not start: cancel them and create them \
                 again without T-0001."
            )
        );
        assert_eq!(stuck_note("T-0005", &all), None);
    }

    /// Regression test: the parent was told to cancel a subtask that was at work.
    #[test]
    fn does_not_say_to_cancel_a_task_that_started_with_the_cancelled_one() {
        // Ready between two of its stages.
        let between = Task {
            started_with: ids(&["T-0001"]),
            ..task("T-0003", TaskState::Ready, None, &["T-0001"])
        };
        let mut all = vec![
            task("T-0002", TaskState::Running, None, &["T-0001"]),
            task("T-0004", TaskState::Ready, None, &["T-0001"]),
        ];
        let running = &all[..1];
        assert_eq!(
            stuck_note("T-0001", running).as_deref(),
            Some("T-0002 already started and goes on with the commits it has of T-0001.")
        );
        all.push(between);
        assert_eq!(
            stuck_note("T-0001", &all).as_deref(),
            Some(
                "T-0004 waits for T-0001 and will not start: cancel it and create it again \
                 without T-0001. T-0002, T-0003 already started and go on with the commits they \
                 have of T-0001."
            )
        );
    }

    #[test]
    fn a_dependency_that_the_task_started_with_is_not_waited_for() {
        let all = [
            task("T-0001", TaskState::Cancelled, None, &[]),
            task("T-0002", TaskState::Running, None, &[]),
        ];
        let later = Task {
            started_with: ids(&["T-0001"]),
            ..task("T-0003", TaskState::Ready, None, &["T-0001", "T-0002"])
        };
        assert_eq!(waiting_on(&later, &all), ids(&["T-0002"]));
    }

    #[test]
    fn the_lookup_versions_give_what_the_list_versions_give() {
        let mut all = family();
        all.push(task("T-0007", TaskState::Running, None, &[]));
        let by_id: HashMap<&str, &Task> = all.iter().map(|task| (task.id.as_str(), task)).collect();
        let state_of = |id: &str| by_id.get(id).map(|task| task.state);
        for each in &all {
            let waiting = task(
                "T-0100",
                TaskState::Ready,
                None,
                &[each.id.as_str(), "T-0099"],
            );
            assert_eq!(
                waiting_on_by(&waiting, state_of),
                waiting_on(&waiting, &all)
            );
            let children = all
                .iter()
                .filter(|other| other.parent_id.as_deref() == Some(each.id.as_str()));
            assert_eq!(open_of(children), open_subtasks(each, &all));
        }
    }

    #[test]
    fn adds_open_subtasks_to_the_dependencies_only_while_a_stage_has_not_started() {
        let mut all = family();
        all.push(task("T-0007", TaskState::Running, None, &[]));
        let ready = task("T-0001", TaskState::Ready, None, &["T-0007"]);
        assert_eq!(
            waits_for(&ready, &all),
            ids(&["T-0007", "T-0002", "T-0005"])
        );
        let running = Task {
            state: TaskState::Running,
            ..ready
        };
        assert_eq!(waits_for(&running, &all), ids(&["T-0007"]));
    }

    fn tasks(list: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
        list.iter()
            .map(|(id, deps)| (id.to_string(), deps.iter().map(|d| d.to_string()).collect()))
            .collect()
    }

    #[test]
    fn finds_a_loop_in_a_chain_of_three() {
        let all = tasks(&[("T-1", &[]), ("T-2", &["T-1"]), ("T-3", &["T-2"])]);
        assert!(makes_cycle("T-1", &["T-3".into()], &all));
        assert!(!makes_cycle("T-3", &["T-1".into()], &all));
        assert!(makes_cycle("T-1", &["T-1".into()], &all));
    }

    fn chain() -> Vec<(String, Vec<String>)> {
        tasks(&[
            ("T-0001", &["T-0002"]),
            ("T-0002", &["T-0003"]),
            ("T-0003", &[]),
            ("T-0004", &[]),
        ])
    }

    #[test]
    fn finds_a_loop_through_other_tasks() {
        assert!(makes_cycle("T-0003", &["T-0001".into()], &chain()));
        assert!(makes_cycle("T-0001", &["T-0001".into()], &chain()));
    }

    #[test]
    fn allows_a_chain_without_a_loop() {
        assert!(!makes_cycle(
            "T-0004",
            &["T-0001".into(), "T-0003".into()],
            &chain()
        ));
        assert!(!makes_cycle("T-0003", &[], &chain()));
    }
}
