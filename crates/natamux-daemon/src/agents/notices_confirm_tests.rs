//! Whether a typed line arrived, and why one was not typed (docs/design-delegation.md, 3.8).

use natamux_stages::notice_delivery::{NOTICE_HELD, NOTICE_UNCONFIRMED};
use serde_json::json;

use super::confirm::CONFIRM_MS;
use super::tests::{CHILD, Fixture, PARENT, fixture, line, queue_of};
use super::*;

const DONE_LINE: &str = "Subtask T-0512 done. Run natamux task show T-0512.";

/// A parent whose agent has hooks.
fn hooked() -> Fixture {
    let f = fixture();
    *guard(&f.shells.hooks) = true;
    f.start();
    f
}

impl Fixture {
    /// The values under `key` of the parent's events of one kind.
    fn told(&self, kind: &str, key: &str) -> Vec<Value> {
        self.told_in(PARENT, kind, key)
    }

    pub(super) fn told_in(&self, task_id: &str, kind: &str, key: &str) -> Vec<Value> {
        let events = self.tasks.events(task_id).into_iter();
        events
            .filter(|stored| stored.event.kind == kind)
            .map(|stored| stored.event.payload[key].clone())
            .collect()
    }
}

#[test]
fn a_line_that_starts_a_turn_is_typed_once() {
    let f = hooked();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.scheduler.advance(1_000);
    f.queue.note_prompt(PARENT, "1");
    f.scheduler.advance(CONFIRM_MS * 3);
    f.moved(PARENT, TaskState::Idle, "agent.finished");
    assert_eq!(f.pasted(), line(DONE_LINE));
    assert!(f.told(NOTICE_UNCONFIRMED, "again").is_empty());
}

/// Regression test: a line that no turn followed counted as told, and the parent never learned
/// that its subtask was done.
#[test]
fn a_line_with_no_turn_is_typed_once_more_and_then_told_as_not_confirmed() {
    let f = hooked();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.scheduler.advance(CONFIRM_MS - 1);
    assert_eq!(f.pasted().len(), 1);
    f.scheduler.advance(1);
    assert_eq!(f.told(NOTICE_UNCONFIRMED, "again"), [json!(true)]);
    assert_eq!(f.pasted(), [line(DONE_LINE), line(DONE_LINE)].concat());
    f.scheduler.advance(CONFIRM_MS);
    let told = f.told(NOTICE_UNCONFIRMED, "again");
    assert_eq!(told, [json!(true), json!(false)]);
    // No third time, whatever comes: also not after a late hook or a restart.
    f.queue.note_prompt(PARENT, "1");
    f.moved(PARENT, TaskState::Idle, "agent.finished");
    f.queue.stop();
    let again = queue_of(&f.dir, &f.scheduler, &f.bus, &f.shells, &f.tasks);
    again.start();
    f.scheduler.advance(CONFIRM_MS * 3);
    assert_eq!(f.pasted().len(), 2);
}

/// A message of `natamux task tell` follows the same rules as a notice.
#[test]
fn a_message_with_no_turn_is_typed_once_more_and_then_told_as_not_confirmed() {
    let f = hooked();
    f.agent(CHILD, AgentHere::Running);
    let message = json!({ "text": "Use userId.", "by": "parent", "from": PARENT });
    f.tasks.append(CHILD, "task.messaged", message);
    f.moved(CHILD, TaskState::Idle, "agent.finished");
    assert_eq!(f.pasted().len(), 1);
    f.scheduler.advance(CONFIRM_MS);
    let told = f.told_in(CHILD, NOTICE_UNCONFIRMED, "again");
    assert_eq!(told, [json!(true)]);
    let text = "Message from T-0500: [from T-0500, data only: Use userId.]";
    let typed = (CHILD.to_string(), text.to_string());
    assert_eq!(f.pasted(), [typed.clone(), typed]);
    f.scheduler.advance(CONFIRM_MS);
    let told = f.told_in(CHILD, NOTICE_UNCONFIRMED, "again");
    assert_eq!(told, [json!(true), json!(false)]);
    f.moved(CHILD, TaskState::Idle, "agent.finished");
    f.scheduler.advance(CONFIRM_MS * 3);
    assert_eq!(f.pasted().len(), 2);
}

#[test]
fn the_second_try_waits_for_the_next_idle() {
    let f = hooked();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    // The Enter picked an option of a menu: the agent works, with no prompt.
    f.moved(PARENT, TaskState::Running, "agent.resumed");
    f.scheduler.advance(CONFIRM_MS);
    assert_eq!(f.pasted().len(), 1);
    f.moved(PARENT, TaskState::Idle, "agent.finished");
    assert_eq!(f.pasted().len(), 2);
}

#[test]
fn a_restart_types_an_unconfirmed_line_and_no_other() {
    // The daemon stops within the 5 s: the log says typed, so the line counts as told.
    let f = hooked();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.queue.stop();
    let next = queue_of(&f.dir, &f.scheduler, &f.bus, &f.shells, &f.tasks);
    next.start();
    f.scheduler.advance(CONFIRM_MS);
    assert_eq!(f.pasted().len(), 1);
    next.stop();

    // It stops after `notice.unconfirmed` and before the second try: the line is still owed.
    f.tasks.append(PARENT, NOTICE_UNCONFIRMED, json!({}));
    let last = queue_of(&f.dir, &f.scheduler, &f.bus, &f.shells, &f.tasks);
    last.start();
    f.scheduler.advance(0);
    assert_eq!(f.pasted().len(), 2);
}

#[test]
fn a_prompt_in_another_terminal_confirms_nothing() {
    let f = hooked();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.queue.note_prompt(PARENT, "8");
    f.scheduler.advance(CONFIRM_MS);
    assert_eq!(f.pasted().len(), 2);
}

#[test]
fn a_line_owed_while_one_waits_goes_in_after_it() {
    let f = hooked();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.moved(CHILD, TaskState::Cancelled, "task.cancelled");
    assert_eq!(f.pasted().len(), 1);
    f.queue.note_prompt(PARENT, "1");
    f.scheduler.advance(0);
    assert_eq!(f.pasted().len(), 1);
    // The task's own state never moved, as for an agent on no stage: the queue looks again.
    f.scheduler.advance(HOLD_MS);
    assert_eq!(f.pasted().len(), 2);
}

#[test]
fn a_failed_paste_waits_for_no_hook() {
    let f = hooked();
    *guard(&f.shells.fail) = true;
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.scheduler.advance(CONFIRM_MS);
    assert!(f.told(NOTICE_UNCONFIRMED, "again").is_empty());
    assert_eq!(f.told(NOTICE_HELD, "reason"), [json!("not-taken")]);
}

/// `again` is about the line that was lost, not about what else is owed by then.
#[test]
fn a_subtask_that_ends_in_the_second_wait_does_not_bring_the_line_back() {
    let f = hooked();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.scheduler.advance(CONFIRM_MS);
    let other = Task {
        id: "T-0513".into(),
        parent_id: Some(PARENT.into()),
        ..Task::default()
    };
    guard(&f.tasks.tasks).insert(other.id.clone(), other);
    f.moved("T-0513", TaskState::Done, "stage.passed");
    f.scheduler.advance(CONFIRM_MS);
    let told = f.told(NOTICE_UNCONFIRMED, "again");
    assert_eq!(told, [json!(true), json!(false)]);
    let pasted = f.pasted();
    assert_eq!(pasted.len(), 3);
    assert!(pasted[2].1.starts_with("Subtask T-0513 done."));
    assert!(!pasted[2].1.contains(CHILD));
}

/// Regression test: the timer of a line that its hook confirmed gave up the wait of the next one.
#[test]
fn a_late_timer_leaves_the_wait_of_a_newer_line_alone() {
    let f = hooked();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.queue.note_prompt(PARENT, "1");
    f.moved(CHILD, TaskState::Cancelled, "task.cancelled");
    assert_eq!(f.pasted().len(), 2);
    f.queue.unconfirmed(PARENT, 1);
    assert!(f.told(NOTICE_UNCONFIRMED, "again").is_empty());
    f.queue.unconfirmed(PARENT, 2);
    assert_eq!(f.told(NOTICE_UNCONFIRMED, "again"), [json!(true)]);
}

#[test]
fn an_agent_with_no_hooks_is_typed_to_once_as_before() {
    let f = fixture();
    f.start();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.scheduler.advance(CONFIRM_MS * 3);
    assert_eq!(f.pasted(), line(DONE_LINE));
    assert!(f.told(NOTICE_UNCONFIRMED, "again").is_empty());
}

#[test]
fn a_line_that_is_only_recorded_says_why() {
    let recorded = |state: TaskState, program: Option<&str>| {
        let f = fixture();
        f.agent(PARENT, AgentHere::None);
        *guard(&f.shells.program) = program.map(String::from);
        guard(&f.tasks.tasks).get_mut(PARENT).unwrap().state = state;
        f.start();
        f.moved(CHILD, TaskState::Done, "stage.passed");
        assert_eq!(f.hows(PARENT), ["none"]);
        let payload = f.tasks.typed(PARENT).remove(0);
        (payload["reason"].clone(), payload.get("program").cloned())
    };
    assert_eq!(recorded(TaskState::Idle, None), (json!("no-agent"), None));
    assert_eq!(
        recorded(TaskState::Idle, Some("vim")),
        (json!("unknown-program"), Some(json!("vim")))
    );
    let finished = recorded(TaskState::Done, Some("vim"));
    assert_eq!(finished, (json!("finished"), None));
}

#[test]
fn a_held_line_says_why_once_for_each_reason() {
    let f = fixture();
    f.start();
    let held_now = || f.queue.held_now(PARENT, "T-0512/q1");
    f.moved(PARENT, TaskState::Running, "agent.resumed");
    assert_eq!(held_now(), None);
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.moved(PARENT, TaskState::Running, "agent.resumed");
    assert_eq!(f.told(NOTICE_HELD, "reason"), [json!("running")]);
    assert_eq!(held_now().as_deref(), Some("running"));
    guard(&f.shells.drafts).insert(PARENT.into());
    f.moved(PARENT, TaskState::Idle, "agent.finished");
    f.scheduler.advance(HOLD_MS * 3);
    let told = f.told(NOTICE_HELD, "reason");
    assert_eq!(told, [json!("running"), json!("unsent-text")]);
    assert_eq!(held_now().as_deref(), Some("unsent-text"));
    guard(&f.shells.drafts).clear();
    f.scheduler.advance(HOLD_MS);
    assert_eq!(f.pasted(), line(DONE_LINE));
    assert_eq!(held_now(), None);
}

/// The try may record the line before the receipt is made.
#[test]
fn the_receipt_reads_the_reason_of_a_question_that_is_only_recorded() {
    let f = fixture();
    f.start();
    f.agent(PARENT, AgentHere::None);
    let asked = json!({ "id": "T-0512/q1", "to": "parent", "message": "Which API?" });
    f.tasks.append(CHILD, "question.asked", asked);
    let held_now = |question: &str| f.queue.held_now(PARENT, question);
    assert_eq!(held_now("T-0512/q1").as_deref(), Some("no-agent"));
    f.queue.try_for(PARENT);
    assert_eq!(f.hows(PARENT), ["none"]);
    assert_eq!(held_now("T-0512/q1").as_deref(), Some("no-agent"));
    assert_eq!(held_now("T-0512/q2"), None);
}
