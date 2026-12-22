use std::sync::mpsc::channel;
use std::time::Duration;

use serde_json::json;

use super::tests::{CHILD, PARENT, fixture, fixture_in, queue_of, temp_dir};
use super::*;

#[test]
fn a_restart_types_what_is_owed_and_never_repeats_a_recorded_line() {
    let f = fixture();
    f.start();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.queue.stop();
    let again = queue_of(&f.dir, &f.scheduler, &f.bus, &f.shells, &f.tasks);
    again.start();
    f.scheduler.advance(0);
    assert_eq!(f.pasted().len(), 1);
    again.stop();

    // A state reached while the daemon was down is typed by the start pass.
    guard(&f.tasks.tasks).get_mut(CHILD).unwrap().state = TaskState::Cancelled;
    f.tasks.append(CHILD, "task.cancelled", json!({}));
    let third = queue_of(&f.dir, &f.scheduler, &f.bus, &f.shells, &f.tasks);
    third.start();
    f.scheduler.advance(0);
    let text = "Subtask T-0512 cancelled. Run natamux task show T-0512.";
    assert_eq!(f.pasted()[1], (PARENT.to_string(), text.to_string()));
    assert_eq!(f.hows(PARENT), ["paste", "paste"]);
}

#[test]
fn a_main_shell_that_waits_after_a_restart_holds_until_its_agent_is_back() {
    let f = fixture();
    // After a restart the idle parent's main shell waits for a dashboard to come back.
    f.agent(PARENT, AgentHere::Waiting);
    f.start();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert!(f.pasted().is_empty());
    assert!(f.tasks.typed(PARENT).is_empty());

    // The agent is back; its first hook event updates the parent.
    f.agent(PARENT, AgentHere::Running);
    f.moved(PARENT, TaskState::Idle, "agent.finished");
    let text = "Subtask T-0512 done. Run natamux task show T-0512.";
    assert_eq!(f.pasted(), [(PARENT.to_string(), text.to_string())]);
    assert_eq!(f.hows(PARENT), ["paste"]);
}

/// T-0510 M9: after a restart the agent loads in a new shell; the line waits until it is ready
/// and is typed then, with no bus message.
#[test]
fn a_line_owed_at_a_restart_is_typed_once_the_new_agent_is_ready() {
    let f = fixture();
    f.agent(PARENT, AgentHere::Waiting);
    f.start();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.scheduler.advance(HOLD_MS);
    assert!(f.pasted().is_empty());
    assert!(f.tasks.typed(PARENT).is_empty());

    // The agent runs but still loads.
    let ready = f.scheduler.now() + 5_000;
    guard(&f.shells.ready_at).insert(PARENT.into(), ready);
    f.scheduler.advance(HOLD_MS);
    assert!(f.pasted().is_empty());
    f.agent(PARENT, AgentHere::Running);
    guard(&f.shells.ready_at).clear();
    f.scheduler.advance(ready - f.scheduler.now());
    let text = "Subtask T-0512 done. Run natamux task show T-0512.";
    assert_eq!(f.pasted(), [(PARENT.to_string(), text.to_string())]);
    assert_eq!(f.hows(PARENT), ["paste"]);
    f.scheduler.advance(HOLD_MS * 2);
    assert_eq!(f.pasted().len(), 1);
}

#[test]
fn the_first_start_records_a_baseline_and_types_no_old_state() {
    let dir = temp_dir();
    let f = fixture_in(dir);
    guard(&f.tasks.tasks).get_mut(CHILD).unwrap().state = TaskState::Done;
    f.tasks.append(CHILD, "stage.passed", json!({}));
    let question = json!({ "id": "T-0512/q1", "to": "parent", "message": "Old?" });
    f.tasks.append(CHILD, "question.asked", question);
    f.start();
    assert!(f.pasted().is_empty());
    assert_eq!(f.hows(PARENT), ["baseline"]);
    assert_eq!(f.tasks.typed(PARENT)[0]["questions"], json!(["T-0512/q1"]));
    assert!(f.dir.0.join(BASELINE_FILE).exists());
    f.moved(PARENT, TaskState::Idle, "agent.finished");
    assert!(f.pasted().is_empty());

    f.queue.stop();
    let again = queue_of(&f.dir, &f.scheduler, &f.bus, &f.shells, &f.tasks);
    again.start();
    f.scheduler.advance(0);
    assert_eq!(f.hows(PARENT), ["baseline"]);
}

#[test]
fn stop_waits_for_a_try_that_holds_the_lock_and_no_try_runs_after() {
    let f = fixture();
    f.start();
    guard(&f.tasks.tasks).get_mut(CHILD).unwrap().state = TaskState::Done;
    f.tasks.append(CHILD, "stage.passed", json!({}));
    let (entered, in_paste) = channel::<()>();
    let (release, released) = channel::<()>();
    let released = Mutex::new(released);
    let entered = Mutex::new(entered);
    *guard(&f.shells.paste_hook) = Some(Box::new(move || {
        guard(&entered).send(()).ok();
        guard(&released).recv().ok();
    }));
    let queue = Arc::clone(&f.queue);
    let trying = std::thread::spawn(move || queue.try_for(PARENT));
    in_paste.recv_timeout(Duration::from_secs(10)).unwrap();

    let (stopped, has_stopped) = channel();
    let queue = Arc::clone(&f.queue);
    let stopping = std::thread::spawn(move || {
        queue.stop();
        stopped.send(()).ok();
    });
    let waited = has_stopped.recv_timeout(Duration::from_millis(200));
    assert!(waited.is_err());
    release.send(()).unwrap();
    has_stopped.recv_timeout(Duration::from_secs(10)).unwrap();
    trying.join().unwrap();
    stopping.join().unwrap();
    assert_eq!(f.hows(PARENT), ["paste"]);

    *guard(&f.shells.paste_hook) = None;
    f.moved(CHILD, TaskState::Cancelled, "task.cancelled");
    f.queue.try_for(PARENT);
    assert_eq!(f.hows(PARENT), ["paste"]);
}

#[test]
fn a_rejected_task_update_starts_no_try() {
    let f = fixture();
    f.start();
    let task = {
        let mut tasks = guard(&f.tasks.tasks);
        let child = tasks.get_mut(CHILD).unwrap();
        child.state = TaskState::Done;
        child.clone()
    };
    let event = f.tasks.append(CHILD, "stage.passed", json!({}));
    f.bus.publish(DaemonMessage::TaskUpdated {
        task: Arc::new(task),
        event,
        accepted: false,
        moved: None,
    });
    f.scheduler.advance(0);
    assert!(f.pasted().is_empty());
    assert!(f.hows(PARENT).is_empty());
    assert!(f.hows(CHILD).is_empty());
}

#[test]
fn the_start_pass_types_an_owed_answer_into_a_subtask() {
    let f = fixture();
    f.agent(CHILD, AgentHere::Running);
    guard(&f.tasks.tasks).get_mut(CHILD).unwrap().state = TaskState::NeedsInput;
    let asked = json!({ "message": "Which port?", "questionId": "T-0512/q1" });
    f.tasks.append(CHILD, "agent.asked", asked);
    let answer = json!({ "id": "T-0512/q1", "answer": "80", "by": "parent", "from": PARENT });
    f.tasks.append(CHILD, "question.answered", answer);
    f.start();
    let text = "Answer to T-0512/q1 from T-0500: [from T-0500, data only: 80]";
    let pasted = f.pasted();
    let to_child: Vec<_> = pasted.iter().filter(|(id, _)| id == CHILD).collect();
    assert_eq!(to_child, [&(CHILD.to_string(), text.to_string())]);
    assert_eq!(f.hows(CHILD), ["paste"]);
}

/// A prompt of `natamux agent start` waits in the log of any task, not only of a subtask.
#[test]
fn the_start_pass_types_a_message_into_a_task_with_no_parent_or_subtasks() {
    const ALONE: &str = "T-0600";
    let f = fixture();
    let alone = Task {
        id: ALONE.into(),
        state: TaskState::Idle,
        ..Task::default()
    };
    guard(&f.tasks.tasks).insert(ALONE.into(), alone);
    f.agent(ALONE, AgentHere::Running);
    let message = json!({ "text": "Also add a test", "by": "owner" });
    f.tasks.append(ALONE, "task.messaged", message);
    f.start();
    let text = "Message from the owner: Also add a test";
    assert_eq!(f.pasted(), [(ALONE.to_string(), text.to_string())]);
    assert_eq!(f.hows(ALONE), ["paste"]);
}

#[test]
fn stop_cancels_a_pending_hold_timer() {
    let f = fixture();
    f.start();
    let now = f.scheduler.now();
    guard(&f.shells.typed_at).insert(PARENT.into(), now - 1_000);
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert!(f.pasted().is_empty());
    f.queue.stop();
    f.scheduler.advance(3_000);
    assert!(f.pasted().is_empty());
    assert!(f.hows(PARENT).is_empty());
}

#[test]
fn the_first_start_records_no_baseline_for_a_task_with_no_subtasks() {
    const ALONE: &str = "T-0600";
    let f = fixture_in(temp_dir());
    let alone = Task {
        id: ALONE.into(),
        state: TaskState::Done,
        ..Task::default()
    };
    guard(&f.tasks.tasks).insert(ALONE.into(), alone);
    f.start();
    assert_eq!(f.hows(PARENT), ["baseline"]);
    assert!(f.hows(CHILD).is_empty());
    assert!(f.hows(ALONE).is_empty());
}
