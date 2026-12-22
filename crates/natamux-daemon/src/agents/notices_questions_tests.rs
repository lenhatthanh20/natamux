//! The queue next to task 4's questions on one bus: an answer typed into an escalated subtask
//! makes its agent resume, and the resume must not close the question a second time.

use std::path::Path;

use natamux_store::task_index::TaskIndex;
use serde_json::json;

use super::tests::{FakeShells, temp_dir};
use super::*;
use crate::agents::question_rules::{ANSWERED, Ask, By, ParentReach};
use crate::agents::questions::{Questions, QuestionsOptions};
use crate::tasks::service::{TaskService, TaskServiceOptions};

struct Services {
    service: TaskService,
    scheduler: Arc<Scheduler>,
    questions: Arc<Questions>,
    shells: Arc<FakeShells>,
    queue: Arc<NoticeQueue>,
}

/// The real task service and questions, and the queue with fake shells, on one bus.
fn services(dir: &Path) -> Services {
    let bus = EventBus::new();
    let scheduler = Scheduler::manual();
    let service = TaskService::new(TaskServiceOptions {
        data_dir: dir.to_path_buf(),
        index: TaskIndex::open(&dir.join("index.sqlite")).unwrap(),
        bus: Arc::clone(&bus),
        now: Some(Arc::new(|| 1_800_000_000_000)),
        settings_of: None,
        clock: None,
    });
    service.init().unwrap();
    let questions = Questions::new(QuestionsOptions {
        tasks: service.clone(),
        bus: Arc::clone(&bus),
        scheduler: Arc::clone(&scheduler),
        minute_ms: 1000,
        now: Arc::new(|| 1_800_000_000_000),
        minutes_of: Arc::new(|_: &Task| 15),
        reach_of: Arc::new(|_: &str| ParentReach {
            has_agent: true,
            main_open: true,
        }),
    });
    questions.start();
    let shells = Arc::new(FakeShells::default());
    let queue = NoticeQueue::new(NoticeOptions {
        scheduler: Arc::clone(&scheduler),
        bus: Arc::clone(&bus),
        shells: Arc::clone(&shells) as Arc<dyn NoticeShells>,
        tasks: Arc::new(service.clone()),
        data_dir: dir.to_path_buf(),
        stalls: None,
    });
    queue.start();
    scheduler.advance(0);
    Services {
        service,
        scheduler,
        questions,
        shells,
        queue,
    }
}

#[test]
fn an_answer_typed_into_an_escalated_subtask_is_typed_and_closed_once() {
    let dir = temp_dir();
    let Services {
        service,
        scheduler,
        questions,
        shells,
        queue,
    } = services(&dir.0);
    let parent = service
        .create_task(Some(&json!({ "title": "Parent" })), &[], true)
        .unwrap()
        .id;
    let child = json!({ "title": "Child", "parentId": parent });
    let subtask = service.create_task(Some(&child), &[], true).unwrap().id;
    let apply = |kind: &str, source: &str| {
        let input = json!({ "source": source, "type": kind, "payload": {} });
        service
            .apply_event(&subtask, Some(&input))
            .unwrap()
            .accepted
    };
    assert!(apply("task.readied", "human"));
    assert!(apply("agent.started", "agent"));
    guard(&shells.agents).insert(subtask.clone(), AgentHere::Running);
    let ask = Ask {
        message: "Which API?".into(),
        escalate: true,
        terminal: Some("1".into()),
        stage: Some("implement".into()),
        by_agent: true,
    };
    let id = questions.ask(&subtask, ask).unwrap();
    scheduler.advance(0);
    assert_eq!(id, format!("{subtask}/q1"));
    assert_eq!(
        service.get_task(&subtask).unwrap().state,
        TaskState::NeedsInput
    );

    let answered = questions.answer(&parent, &id, "REST", By::Owner).unwrap();
    assert!(answered.answered);
    scheduler.advance(0);
    let pasted = guard(&shells.pasted).clone();
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].0, subtask);
    assert!(pasted[0].1.starts_with(&format!("Answer to {id} from ")));
    assert!(pasted[0].1.ends_with("REST"));
    let typed = |task: &str| -> Vec<Value> {
        let events = service.list_events(task).unwrap();
        let typed = events.into_iter().filter(|e| e.event.kind == NOTICE_TYPED);
        typed.map(|e| Value::Object(e.event.payload)).collect()
    };
    let notices = typed(&subtask);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["answers"], json!([id]));
    assert_eq!(notices[0]["how"], "paste");

    // The agent took the answer: its hook resumes it.
    assert!(apply("agent.resumed", "agent"));
    scheduler.advance(0);
    assert_eq!(
        service.get_task(&subtask).unwrap().state,
        TaskState::Running
    );
    let events = service.list_events(&subtask).unwrap();
    let answers: Vec<_> = events.iter().filter(|e| e.event.kind == ANSWERED).collect();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0].event.payload["by"], "owner");
    assert_eq!(guard(&shells.pasted).len(), 1);
    assert_eq!(typed(&subtask).len(), 1);
    queue.stop();
    questions.stop();
}

#[test]
fn an_answer_while_the_subtask_waits_for_a_permission_prompt_waits_for_idle() {
    let dir = temp_dir();
    let Services {
        service,
        scheduler,
        questions,
        shells,
        queue,
    } = services(&dir.0);
    let parent = service
        .create_task(Some(&json!({ "title": "Parent" })), &[], true)
        .unwrap()
        .id;
    let child = json!({ "title": "Child", "parentId": parent });
    let subtask = service.create_task(Some(&child), &[], true).unwrap().id;
    let apply = |kind: &str, source: &str| {
        let input = json!({ "source": source, "type": kind, "payload": {} });
        service
            .apply_event(&subtask, Some(&input))
            .unwrap()
            .accepted
    };
    assert!(apply("task.readied", "human"));
    assert!(apply("agent.started", "agent"));
    guard(&shells.agents).insert(subtask.clone(), AgentHere::Running);
    // A permission prompt: accepted, with no questionId.
    assert!(apply("agent.asked", "agent"));
    let ask = Ask {
        message: "Which API?".into(),
        escalate: true,
        terminal: Some("1".into()),
        stage: Some("implement".into()),
        by_agent: true,
    };
    let id = questions.ask(&subtask, ask).unwrap();
    scheduler.advance(0);
    let events = service.list_events(&subtask).unwrap();
    let asked: Vec<_> = events
        .iter()
        .filter(|e| e.event.kind == "agent.asked")
        .collect();
    assert_eq!(asked.len(), 2);
    assert!(!asked[1].accepted);
    assert_eq!(asked[1].event.payload["questionId"], json!(id));

    questions.answer(&parent, &id, "REST", By::Owner).unwrap();
    scheduler.advance(0);
    let typed = |task: &str| -> Vec<Value> {
        let events = service.list_events(task).unwrap();
        let typed = events.into_iter().filter(|e| e.event.kind == NOTICE_TYPED);
        typed.map(|e| Value::Object(e.event.payload)).collect()
    };
    assert!(guard(&shells.pasted).is_empty());
    assert!(typed(&subtask).is_empty());

    assert!(apply("agent.resumed", "agent"));
    scheduler.advance(0);
    assert!(guard(&shells.pasted).is_empty());
    assert!(apply("agent.finished", "agent"));
    scheduler.advance(0);
    let pasted = guard(&shells.pasted).clone();
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].0, subtask);
    assert!(pasted[0].1.starts_with(&format!("Answer to {id} from ")));
    let notices = typed(&subtask);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["answers"], json!([id]));
    queue.stop();
    questions.stop();
}
