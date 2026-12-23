//! The queue on the real task service: its records keep the receiver's `updated_at`.

use std::sync::atomic::{AtomicI64, Ordering};

use natamux_proto::tasks::task::PullRequestStatus;
use natamux_store::task_index::TaskIndex;
use serde_json::json;

use super::tests::{FakeShells, TempDir, temp_dir};
use super::*;
use crate::tasks::service::{TaskService, TaskServiceOptions};

const HOUR_MS: i64 = 3_600_000;

struct Setup {
    dir: TempDir,
    time: Arc<AtomicI64>,
    bus: Arc<EventBus>,
    service: TaskService,
    scheduler: Arc<Scheduler>,
}

fn setup() -> Setup {
    let dir = temp_dir();
    let time = Arc::new(AtomicI64::new(1_800_000_000_000));
    let read = Arc::clone(&time);
    let bus = EventBus::new();
    let service = TaskService::new(TaskServiceOptions {
        data_dir: dir.0.clone(),
        index: TaskIndex::open(&dir.0.join("index.sqlite")).unwrap(),
        bus: Arc::clone(&bus),
        now: Some(Arc::new(move || read.load(Ordering::SeqCst))),
        settings_of: None,
        clock: None,
    });
    Setup {
        dir,
        time,
        bus,
        service,
        scheduler: Scheduler::manual(),
    }
}

impl Setup {
    fn create(&self, input: Value) -> Task {
        self.service.create_task(Some(&input), &[], true).unwrap()
    }

    fn human(&self, task_id: &str, input: Value) {
        self.service.apply_event(task_id, Some(&input)).unwrap();
    }

    fn done(&self, task_id: &str) {
        let payload = json!({ "to": "done" });
        let input = json!({ "source": "human", "type": "state.overridden", "payload": payload });
        self.human(task_id, input);
    }

    fn start(&self) -> Arc<NoticeQueue> {
        let shells: Arc<dyn NoticeShells> = Arc::new(FakeShells::default());
        let tasks: Arc<dyn NoticeTasks> = Arc::new(self.service.clone());
        let queue = NoticeQueue::new(NoticeOptions {
            scheduler: Arc::clone(&self.scheduler),
            bus: Arc::clone(&self.bus),
            shells,
            tasks,
            data_dir: self.dir.0.clone(),
            stalls: None,
        });
        queue.start();
        self.scheduler.advance(0);
        queue
    }

    fn hows(&self, task_id: &str) -> Vec<String> {
        let events = self.service.list_events(task_id).unwrap();
        let typed = events.iter().filter(|e| e.event.kind == NOTICE_TYPED);
        let how = |e: &StoredEvent| e.event.payload["how"].as_str().map(String::from);
        typed.filter_map(how).collect()
    }

    fn updated_at(&self, task_id: &str) -> String {
        self.service.get_task(task_id).unwrap().updated_at
    }
}

#[test]
fn the_baseline_keeps_the_parents_updated_at() {
    let s = setup();
    let parent = s.create(json!({ "title": "Release" }));
    let child = s.create(json!({ "title": "Notes", "parentId": parent.id }));
    s.done(&child.id);
    s.done(&parent.id);
    let before = s.updated_at(&parent.id);
    s.time.fetch_add(HOUR_MS, Ordering::SeqCst);
    let queue = s.start();
    assert_eq!(s.hows(&parent.id), ["baseline"]);
    assert_eq!(s.updated_at(&parent.id), before);
    queue.stop();
}

#[test]
fn a_none_record_keeps_a_done_parents_updated_at() {
    let s = setup();
    std::fs::write(s.dir.0.join(BASELINE_FILE), "1\n").unwrap();
    let parent = s.create(json!({ "title": "Release" }));
    let child = s.create(json!({ "title": "Notes", "parentId": parent.id }));
    s.done(&parent.id);
    let before = s.updated_at(&parent.id);
    let queue = s.start();
    s.time.fetch_add(HOUR_MS, Ordering::SeqCst);
    s.human(
        &child.id,
        json!({ "source": "human", "type": "task.cancelled" }),
    );
    s.scheduler.advance(0);
    assert_eq!(s.hows(&parent.id), ["none"]);
    assert_eq!(s.updated_at(&parent.id), before);
    queue.stop();
}

/// Regression test: the store refuses `pr.merged` of a done task, so no try ran for the parent.
#[test]
fn a_merge_after_the_subtask_was_done_is_told_to_the_parent() {
    let s = setup();
    std::fs::write(s.dir.0.join(BASELINE_FILE), "1\n").unwrap();
    let parent = s.create(json!({ "title": "Release" }));
    let child = s.create(json!({ "title": "Notes", "parentId": parent.id }));
    s.done(&parent.id);
    let queue = s.start();
    let status = |state: &str| {
        let status = PullRequestStatus {
            state: state.into(),
            checks: "passing".into(),
            ..PullRequestStatus::default()
        };
        let recorded = s.service.record_pull_request_status(&child.id, status);
        recorded.unwrap();
        s.scheduler.advance(0);
    };
    let url = json!({ "url": "https://github.com/o/r/pull/830" });
    s.service.record_git(&child.id, "pr.opened", url).unwrap();
    status("open");
    s.done(&child.id);
    s.scheduler.advance(0);
    status("merged");
    let events = s.service.list_events(&parent.id).unwrap();
    let typed = events.iter().filter(|e| e.event.kind == NOTICE_TYPED);
    let texts: Vec<&str> = typed
        .filter_map(|e| e.event.payload["text"].as_str())
        .collect();
    let id = &child.id;
    assert_eq!(
        texts,
        [
            format!(
                "Subtask {id} done, PR #830 is open (not merged yet), CI passing. \
                 Run natamux task show {id}."
            ),
            format!("Subtask {id}: PR #830 is merged. Pull your branch to get its work."),
        ]
    );
    queue.stop();
}

/// `natamux task back`: the parent gets one more line when the subtask is done again.
#[test]
fn a_subtask_that_was_sent_back_is_told_once_more_when_it_is_done_again() {
    let s = setup();
    std::fs::write(s.dir.0.join(BASELINE_FILE), "1\n").unwrap();
    let parent = s.create(json!({ "title": "Release" }));
    let child = s.create(json!({ "title": "Notes", "parentId": parent.id }));
    s.done(&parent.id);
    let queue = s.start();
    s.done(&child.id);
    s.scheduler.advance(0);
    assert_eq!(s.hows(&parent.id), ["none"]);

    let payload = json!({ "to": "implement", "by": "parent", "from": parent.id });
    let back = json!({ "source": "system", "type": "stage.reopened", "payload": payload });
    s.human(&child.id, back);
    s.scheduler.advance(0);
    assert!(!s.service.get_task(&child.id).unwrap().state.is_finished());
    assert_eq!(s.hows(&parent.id), ["none"]);

    s.done(&child.id);
    s.scheduler.advance(0);
    assert_eq!(s.hows(&parent.id), ["none", "none"]);
    queue.stop();
}
