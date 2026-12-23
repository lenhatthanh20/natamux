//! `natamux task back`: the agent of a parent sends its done subtask back to a stage.

use natamux_daemon::agents::parent_verbs::send_back;
use natamux_daemon::stages::errors::StageResult;
use natamux_daemon::terminals::shell_files::read_ended_shells;
use natamux_proto::tasks::task::{PullRequestStatus, Task, TaskState};
use serde_json::{Value, json};

use crate::Fixture;
use crate::subtasks::{finish, start};
use crate::support::SIZE;

/// A parent and its subtask, whose only stage is done. No person decided anything.
fn done_subtask(f: &Fixture) -> (Task, Task) {
    f.set_stages(json!([{ "id": "implement", "kind": "agent", "gate": "auto" }]));
    let parent = f.created(json!({ "title": "Export", "agent": "claude-code" }));
    let child = done_child(f, &parent, json!([]));
    (parent, child)
}

fn done_child(f: &Fixture, parent: &Task, depends_on: Value) -> Task {
    let child = f.created(json!({
        "title": "Part", "parentId": parent.id, "agent": "claude-code", "dependsOn": depends_on,
    }));
    f.with_workspace(&child.id);
    start(f, &child.id);
    f.settle();
    assert_eq!(f.task(&child.id).state, TaskState::Running);
    pass(f, &child.id);
    f.task(&child.id)
}

/// The work of the subtask is accepted, with no person in it.
fn pass(f: &Fixture, id: &str) {
    f.apply(
        id,
        json!({ "source": "system", "type": "stage.passed", "payload": { "stage": "implement" } }),
    );
    assert_eq!(f.task(id).state, TaskState::Done);
}

fn back(f: &Fixture, child: &Task, to: &str) -> StageResult<Task> {
    let parent = child.parent_id.as_deref().unwrap();
    let sent = send_back(&f.runner.run, &child.id, to, " Add tests ", parent);
    f.settle();
    sent
}

fn refusal(f: &Fixture, child: &Task) -> String {
    back(f, child, "implement").unwrap_err().to_string()
}

#[test]
fn starts_the_stage_again_in_the_same_workspace_with_the_message_of_the_parent() {
    let f = Fixture::new();
    let (parent, child) = done_subtask(&f);
    assert!(!read_ended_shells(&f.data_dir, &child.id).is_empty());

    back(&f, &child, "implement").unwrap();

    let sent = f.task(&child.id);
    assert_eq!(sent.state, TaskState::Running);
    assert_eq!(sent.workspace, child.workspace);
    let event = f.last_of(&child.id, "stage.reopened").unwrap();
    assert_eq!(event.source, "system");
    assert_eq!(
        Value::Object(event.payload),
        json!({
            "to": "implement", "reason": "Add tests", "by": "parent", "from": parent.id,
            "byAgent": true,
        })
    );
    let id = &parent.id;
    let asked = format!("What to change: Message from {id}: [from {id}, data only: Add tests]");
    let script = f.launch_script(&child.id, "1");
    assert!(script.contains(&asked), "{script}");
    // The screens of the first round do not stand for the second one.
    assert!(read_ended_shells(&f.data_dir, &child.id).is_empty());

    pass(&f, &child.id);
    assert!(!read_ended_shells(&f.data_dir, &child.id).is_empty());
}

#[test]
fn refuses_a_subtask_that_is_not_done_and_a_stage_with_no_agent() {
    let f = Fixture::new();
    let (_, child) = done_subtask(&f);
    let error = back(&f, &child, "release").unwrap_err().to_string();
    assert!(error.ends_with("Its agent stages: implement"), "{error}");
    assert_eq!(f.task(&child.id).state, TaskState::Done);

    back(&f, &child, "implement").unwrap();
    let id = &child.id;
    assert_eq!(refusal(&f, &child), format!("{id} is running, not done"));
    f.apply(id, json!({ "source": "human", "type": "task.cancelled" }));
    assert_eq!(refusal(&f, &child), format!("{id} is cancelled, not done"));
}

#[test]
fn refuses_after_the_merge_or_with_no_workspace() {
    let f = Fixture::new();
    let (_, child) = done_subtask(&f);
    let merged = PullRequestStatus {
        state: "merged".into(),
        checks: "passing".into(),
        ..PullRequestStatus::default()
    };
    f.tasks
        .record_pull_request_status(&child.id, merged)
        .unwrap();
    assert!(refusal(&f, &child).contains("is merged"));

    let f = Fixture::new();
    let (_, child) = done_subtask(&f);
    f.remove_workspace(&child.id);
    assert!(refusal(&f, &child).contains("is gone"));
    assert_eq!(f.task(&child.id).state, TaskState::Done);
}

#[test]
fn refuses_when_the_parent_ended_or_has_no_place_for_an_open_subtask() {
    let f = Fixture::new();
    let (parent, child) = done_subtask(&f);
    for _ in 0..5 {
        f.created(json!({ "title": "More", "parentId": parent.id }));
    }
    assert!(refusal(&f, &child).contains("has 5 open subtasks"));
    finish(&f, &parent.id);
    let ended = format!("{} is already done", parent.id);
    assert_eq!(refusal(&f, &child), ended);
}

/// Regression test: it waited for the other one, then started without the text of the parent.
#[test]
fn refuses_while_a_task_it_depends_on_is_open_again() {
    let f = Fixture::new();
    let (parent, first) = done_subtask(&f);
    let second = done_child(&f, &parent, json!([first.id]));
    back(&f, &first, "implement").unwrap();

    let (id, on) = (&second.id, &first.id);
    let waits = format!("{id} waits for {on} to be done. Send it back after that");
    assert_eq!(refusal(&f, &second), waits);
    assert_eq!(f.task(id).state, TaskState::Done);

    pass(&f, on);
    back(&f, &second, "implement").unwrap();
    assert!(f.launch_script(id, "1").contains("Add tests"));
}

/// Regression test: with a dependency that is never done again, nobody could send it back.
#[test]
fn sends_back_a_subtask_that_started_with_a_task_that_was_cancelled_later() {
    let f = Fixture::new();
    let (parent, first) = done_subtask(&f);
    let second = done_child(&f, &parent, json!([first.id]));
    back(&f, &first, "implement").unwrap();
    let cancelled = json!({ "source": "human", "type": "task.cancelled" });
    f.apply(&first.id, cancelled);

    back(&f, &second, "implement").unwrap();

    assert_eq!(f.task(&second.id).state, TaskState::Running);
    assert!(f.launch_script(&second.id, "1").contains("Add tests"));
}

/// Regression test: the agent of a reopened Terminal 1 got the prompt, but its shell has a revoked
/// agent token, so its `natamux done` was refused.
#[test]
fn ends_the_agent_that_a_person_reopened_and_starts_in_a_new_shell() {
    let f = Fixture::new();
    let (_, child) = done_subtask(&f);
    f.runner.run.reopen_agent(&child.id).unwrap();
    f.settle();
    let reopened = f.ptys().pop().unwrap();
    let before = f.ptys().len();
    // A shell that no stage uses, such as one with a dev server.
    f.terminals.run(&child.id, "ls", "9", SIZE).unwrap();
    let other = f.ptys().pop().unwrap();

    back(&f, &child, "implement").unwrap();

    assert!(reopened.killed());
    assert!(!reopened.written().concat().contains("Add tests"));
    assert!(!other.killed());
    assert_eq!(f.ptys().len(), before + 2);
    assert!(f.launch_script(&child.id, "1").contains("Add tests"));
}

#[test]
fn counts_the_send_backs_of_the_parent_for_the_limit() {
    let f = Fixture::new();
    let (_, child) = done_subtask(&f);
    f.set_send_back_limit(Some(1));
    back(&f, &child, "implement").unwrap();
    pass(&f, &child.id);

    let error = refusal(&f, &child);
    assert!(error.contains("went back 1 times already"), "{error}");
    assert_eq!(f.task(&child.id).state, TaskState::Done);
}
