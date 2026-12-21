//! The queue on the real task service: its records keep the receiver's `updated_at`.

use std::sync::atomic::{AtomicI64, Ordering};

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
