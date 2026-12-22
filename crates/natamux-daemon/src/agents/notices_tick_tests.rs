//! The notices of stalled subtasks and the messages to a subtask, in the queue.

use std::sync::atomic::{AtomicI64, Ordering};

use natamux_core::js::parse_iso_millis;
use natamux_proto::tasks::task::TaskState;
use natamux_stages::notice_delivery::{NOTICE_HELD, NOTICE_UNCONFIRMED};
use serde_json::json;

use super::super::tests::{CHILD, Fixture, PARENT, fixture};
use super::super::{AgentHere, NoticeOptions, NoticeShells, NoticeTasks, guard};
use super::*;

const MINUTE_MS: u64 = 60_000;
/// The time of every event in the fake log.
const AT: &str = "2026-12-21T01:00:00.000Z";

/// A queue on the fakes of `f` with the notice of an idle subtask on after 15 minutes. The event
/// clock starts at `AT` and is moved by the test.
fn queue_with_stalls(f: &Fixture) -> (Arc<NoticeQueue>, Arc<AtomicI64>) {
    let time = Arc::new(AtomicI64::new(parse_iso_millis(AT).unwrap()));
    let read = Arc::clone(&time);
    let queue = NoticeQueue::new(NoticeOptions {
        scheduler: Arc::clone(&f.scheduler),
        bus: Arc::clone(&f.bus),
        shells: Arc::clone(&f.shells) as Arc<dyn NoticeShells>,
        tasks: Arc::clone(&f.tasks) as Arc<dyn NoticeTasks>,
        data_dir: f.dir.0.clone(),
        stalls: Some(Stalls {
            minute_ms: MINUTE_MS,
            now: Arc::new(move || read.load(Ordering::SeqCst)),
            settings_of: Arc::new(|_: &Task| StallSettings {
                idle_minutes: Some(15),
                ..StallSettings::default()
            }),
        }),
    });
    queue.start();
    f.scheduler.advance(0);
    (queue, time)
}

fn minutes_pass(f: &Fixture, time: &AtomicI64, minutes: u64) {
    for _ in 0..minutes {
        time.fetch_add(60_000, Ordering::SeqCst);
        f.scheduler.advance(MINUTE_MS);
    }
}

#[test]
fn an_idle_subtask_is_told_once_with_no_event_and_not_again_after_a_restart() {
    let f = fixture();
    let (queue, time) = queue_with_stalls(&f);
    f.moved(CHILD, TaskState::Idle, "agent.finished");
    minutes_pass(&f, &time, 14);
    assert!(f.pasted().is_empty());
    minutes_pass(&f, &time, 1);
    let pasted = f.pasted();
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].0, PARENT);
    assert!(pasted[0].1.contains("without natamux done"), "{pasted:?}");
    minutes_pass(&f, &time, 5);
    queue.stop();

    let (_restarted, time) = queue_with_stalls(&f);
    minutes_pass(&f, &time, 90);
    assert_eq!(f.pasted().len(), 1);
}

#[test]
fn a_stall_notice_with_no_turn_is_typed_once_more_and_then_no_more() {
    let f = fixture();
    *guard(&f.shells.hooks) = true;
    let (queue, time) = queue_with_stalls(&f);
    f.moved(CHILD, TaskState::Idle, "agent.finished");
    minutes_pass(&f, &time, 15);
    assert_eq!(f.pasted().len(), 1);
    minutes_pass(&f, &time, 5);
    assert_eq!(f.pasted().len(), 2);
    let told = f.told_in(PARENT, NOTICE_UNCONFIRMED, "again");
    assert_eq!(told, [json!(true), json!(false)]);
    queue.stop();
}

#[test]
fn a_stopped_queue_ticks_no_more() {
    let f = fixture();
    let (queue, time) = queue_with_stalls(&f);
    f.moved(CHILD, TaskState::Idle, "agent.finished");
    queue.stop();
    minutes_pass(&f, &time, 60);
    assert!(f.pasted().is_empty());
}

#[test]
fn a_message_is_typed_at_the_next_idle_of_the_subtask_and_once() {
    let f = fixture();
    f.agent(CHILD, AgentHere::Running);
    f.start();
    let message = json!({ "text": "Use userId.", "by": "parent", "from": PARENT });
    f.tasks.append(CHILD, "task.messaged", message);
    f.moved(CHILD, TaskState::Running, "agent.resumed");
    assert!(f.pasted().is_empty());

    f.moved(CHILD, TaskState::Idle, "agent.finished");
    f.moved(CHILD, TaskState::Idle, "agent.finished");
    let line = "Message from T-0500: [from T-0500, data only: Use userId.]";
    assert_eq!(f.pasted(), [(CHILD.to_string(), line.to_string())]);
}

/// A line with nobody there is recorded only, and then nobody would ever read the message.
#[test]
fn a_message_waits_while_the_subtask_has_no_agent() {
    let f = fixture();
    f.start();
    let message = json!({ "text": "Use userId.", "by": "owner" });
    f.tasks.append(CHILD, "task.messaged", message);
    f.moved(CHILD, TaskState::Idle, "agent.finished");
    assert!(f.hows(CHILD).is_empty());
    let held = f.told_in(CHILD, NOTICE_HELD, "reason");
    assert_eq!(held, [json!("no-agent")]);

    f.agent(CHILD, AgentHere::Running);
    f.moved(CHILD, TaskState::Idle, "agent.finished");
    assert_eq!(f.hows(CHILD), ["paste"]);
}
