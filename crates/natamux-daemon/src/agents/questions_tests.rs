use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering};

use natamux_proto::events::task_event::StoredEvent;
use natamux_store::task_index::TaskIndex;

use super::*;
use crate::tasks::service::TaskServiceOptions;

/// One minute of the setting, in ms.
const MINUTE: u64 = 1000;
const START: i64 = 1_766_300_000_000;

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_dir() -> TempDir {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::SeqCst);
    let name = format!("natamux-questions-{}-{count}", std::process::id());
    let path = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&path).unwrap();
    TempDir(path)
}

/// What the fakes read: the clock, `askParentMinutes` and the parent's agent.
#[derive(Clone)]
struct World {
    time: Arc<AtomicI64>,
    minutes: Arc<AtomicU64>,
    reach: Arc<Mutex<ParentReach>>,
}

struct Setup {
    // Dropped last: the services hold files in it.
    _dir: TempDir,
    world: World,
    scheduler: Arc<Scheduler>,
    tasks: TaskService,
    questions: Arc<Questions>,
    parent: String,
    subtask: String,
}

fn services(
    dir: &TempDir,
    world: &World,
    scheduler: &Arc<Scheduler>,
) -> (TaskService, Arc<Questions>) {
    let bus = EventBus::new();
    let read = Arc::clone(&world.time);
    let tasks = TaskService::new(TaskServiceOptions {
        data_dir: dir.0.clone(),
        index: TaskIndex::open(&dir.0.join("index.sqlite")).unwrap(),
        bus: Arc::clone(&bus),
        now: Some(Arc::new(move || read.load(Ordering::SeqCst))),
        settings_of: None,
        clock: None,
    });
    tasks.init().unwrap();
    let (now, minutes, reach) = (
        Arc::clone(&world.time),
        Arc::clone(&world.minutes),
        Arc::clone(&world.reach),
    );
    let questions = Questions::new(QuestionsOptions {
        tasks: tasks.clone(),
        bus,
        scheduler: Arc::clone(scheduler),
        minute_ms: MINUTE,
        now: Arc::new(move || now.load(Ordering::SeqCst)),
        minutes_of: Arc::new(move |_: &Task| minutes.load(Ordering::SeqCst)),
        reach_of: Arc::new(move |_: &str| *reach.lock().unwrap()),
    });
    questions.start();
    (tasks, questions)
}

/// A parent with an agent and a running subtask.
fn setup() -> Setup {
    let dir = temp_dir();
    let world = World {
        time: Arc::new(AtomicI64::new(START)),
        minutes: Arc::new(AtomicU64::new(15)),
        reach: Arc::new(Mutex::new(ParentReach {
            has_agent: true,
            main_open: true,
        })),
    };
    let scheduler = Scheduler::manual();
    let (tasks, questions) = services(&dir, &world, &scheduler);
    let parent = tasks
        .create_task(Some(&json!({ "title": "Parent" })), &[], true)
        .unwrap()
        .id;
    let child = json!({ "title": "Child", "parentId": parent });
    let subtask = tasks.create_task(Some(&child), &[], true).unwrap().id;
    let setup = Setup {
        _dir: dir,
        world,
        scheduler,
        tasks,
        questions,
        parent,
        subtask,
    };
    setup.apply(&setup.subtask, "task.readied", "human", json!({}));
    setup.apply(&setup.subtask, "agent.started", "agent", json!({}));
    setup
}

impl Setup {
    fn apply(&self, id: &str, kind: &str, source: &str, payload: Value) -> bool {
        let input = json!({ "source": source, "type": kind, "payload": payload });
        self.tasks.apply_event(id, Some(&input)).unwrap().accepted
    }

    fn set_state(&self, id: &str, to: &str) {
        let moved = self.apply(id, "state.overridden", "human", json!({ "to": to }));
        assert!(moved);
    }

    fn state(&self, id: &str) -> TaskState {
        self.tasks.get_task(id).unwrap().state
    }

    fn ask(&self, message: &str, escalate: bool) -> Result<String, QuestionError> {
        let ask = Ask {
            message: message.into(),
            escalate,
            terminal: Some("1".into()),
            stage: Some("implement".into()),
            by_agent: true,
        };
        self.questions.ask(&self.subtask, ask)
    }

    fn logged(&self, kind: &str) -> Vec<StoredEvent> {
        let events = self.tasks.list_events(&self.subtask).unwrap();
        events
            .into_iter()
            .filter(|stored| stored.event.kind == kind)
            .collect()
    }

    fn reasons(&self) -> Vec<String> {
        self.logged(ESCALATED)
            .iter()
            .map(|stored| {
                let payload = &stored.event.payload;
                format!("{} {}", payload["id"], payload["reason"])
            })
            .collect()
    }

    fn answer(&self, question: &str, answer: &str, by: By) -> Result<Answered, QuestionError> {
        self.questions.answer(&self.parent, question, answer, by)
    }

    /// Moves the clock by `ms` and runs the timers due by then.
    fn wait(&self, ms: u64) {
        self.world.time.fetch_add(ms as i64, Ordering::SeqCst);
        self.scheduler.advance(ms);
    }
}

fn answered(answered: bool, by: &str) -> Answered {
    Answered {
        answered,
        by: by.into(),
    }
}

/// Checks the escalation of `id`: its reason, and the `agent.asked` that names it.
fn assert_escalated(setup: &Setup, id: &str, reason: &str, moved: bool) {
    assert_eq!(setup.reasons(), [format!("\"{id}\" \"{reason}\"")]);
    let asked = setup.logged("agent.asked");
    let last = asked.last().unwrap();
    assert_eq!(last.event.source, "system");
    assert_eq!(last.event.payload["questionId"], id);
    assert_eq!(last.event.payload["message"], "Which API?");
    assert_eq!(last.event.payload["stage"], "implement");
    assert_eq!(last.event.payload["terminal"], "1");
    assert_eq!(last.accepted, moved);
}

#[test]
fn numbers_the_questions_of_a_subtask_from_1_and_keeps_its_state() {
    let setup = setup();
    let id = format!("{}/q1", setup.subtask);
    assert_eq!(setup.ask("  Which API?  ", false).unwrap(), id);
    let second = format!("{}/q2", setup.subtask);
    assert_eq!(setup.ask("And the port?", false).unwrap(), second);
    let asked = setup.logged(ASKED);
    assert_eq!(
        Value::Object(asked[0].event.payload.clone()),
        json!({
            "id": id, "to": "parent", "message": "Which API?", "terminal": "1",
            "stage": "implement",
        })
    );
    assert_eq!(asked[0].event.source, "agent");
    assert_eq!(setup.state(&setup.subtask), TaskState::Running);
    assert!(setup.logged(ESCALATED).is_empty());
}

#[test]
fn refuses_a_task_without_a_parent_and_a_question_of_the_wrong_length() {
    let setup = setup();
    let error = setup
        .questions
        .ask(&setup.parent, Ask::default())
        .unwrap_err()
        .to_string();
    let parent = &setup.parent;
    assert_eq!(
        error,
        format!("{parent} has no parent task. Ask the owner with natamux ask \"<question>\".")
    );
    for wrong in ["   ".to_string(), "x".repeat(2001)] {
        let error = setup.ask(&wrong, false).unwrap_err();
        assert!(matches!(error, QuestionError::Invalid(_)), "{error}");
    }
    assert!(setup.ask(&"x".repeat(2000), false).is_ok());
    assert_eq!(setup.logged(ASKED).len(), 1);
}

#[test]
fn escalates_at_once_on_escalate() {
    let setup = setup();
    let id = setup.ask("Which API?", true).unwrap();
    assert_escalated(&setup, &id, "agent", true);
    assert_eq!(setup.state(&setup.subtask), TaskState::NeedsInput);
}

#[test]
fn escalates_at_once_when_the_parent_is_done_or_cancelled() {
    for (kind, payload) in [
        ("state.overridden", json!({ "to": "done" })),
        ("task.cancelled", json!({})),
    ] {
        let setup = setup();
        assert!(setup.apply(&setup.parent, kind, "human", payload));
        let id = setup.ask("Which API?", false).unwrap();
        assert_escalated(&setup, &id, "parent-finished", true);
        assert_eq!(setup.state(&setup.subtask), TaskState::NeedsInput);
    }
}

#[test]
fn escalates_at_once_when_the_parent_has_no_agent_and_none_comes_back() {
    let no_agent = |has_agent, main_open| ParentReach {
        has_agent,
        main_open,
    };
    // Its agent is turned off, or its main terminal is closed with no paused session.
    for (without_agent, reach) in [
        (true, no_agent(false, true)),
        (false, no_agent(false, false)),
    ] {
        let setup = setup();
        let parent = &setup.parent;
        setup
            .tasks
            .set_without_agent(parent, without_agent)
            .unwrap();
        *setup.world.reach.lock().unwrap() = reach;
        let id = setup.ask("Which API?", false).unwrap();
        assert_escalated(&setup, &id, "parent-no-agent", true);
        assert_eq!(setup.state(&setup.subtask), TaskState::NeedsInput);
    }
    // A paused session can be woken: the question waits for the parent.
    let setup = setup();
    *setup.world.reach.lock().unwrap() = no_agent(true, false);
    setup.ask("Which API?", false).unwrap();
    assert!(setup.logged(ESCALATED).is_empty());
    assert_eq!(setup.state(&setup.subtask), TaskState::Running);
}

#[test]
fn escalates_a_question_of_a_subtask_that_cannot_move_to_needs_input() {
    let setup = setup();
    setup.set_state(&setup.subtask, "review");
    let id = setup.ask("Which API?", true).unwrap();
    assert_escalated(&setup, &id, "agent", false);
    assert_eq!(setup.state(&setup.subtask), TaskState::Review);
}

#[test]
fn the_tick_escalates_once_when_the_time_is_up_and_not_before() {
    let setup = setup();
    let id = setup.ask("Which API?", false).unwrap();
    setup.wait(15 * MINUTE - 1);
    assert!(setup.logged(ESCALATED).is_empty());
    setup.wait(MINUTE);
    assert_escalated(&setup, &id, "timeout", true);
    setup.wait(5 * MINUTE);
    assert_eq!(setup.logged(ESCALATED).len(), 1);
    assert_eq!(setup.logged("agent.asked").len(), 1);
}

#[test]
fn the_tick_reads_a_changed_setting() {
    let setup = setup();
    let id = setup.ask("Which API?", false).unwrap();
    setup.wait(3 * MINUTE);
    assert!(setup.logged(ESCALATED).is_empty());
    setup.world.minutes.store(4, Ordering::SeqCst);
    setup.wait(MINUTE);
    assert_escalated(&setup, &id, "timeout", true);
}

#[test]
fn the_tick_escalates_when_the_parent_finishes_later() {
    let setup = setup();
    let id = setup.ask("Which API?", false).unwrap();
    setup.wait(MINUTE);
    assert!(setup.logged(ESCALATED).is_empty());
    setup.set_state(&setup.parent, "done");
    setup.wait(MINUTE);
    assert_escalated(&setup, &id, "parent-finished", true);
}

/// Regression test: the parent's agent was checked only at ask time, so the question of a parent
/// whose agent crashed later waited for the timeout.
#[test]
fn the_tick_escalates_when_the_parent_has_no_agent_at_two_ticks_in_a_row() {
    let setup = setup();
    let has_agent = |has_agent: bool| {
        // The shell of a crashed agent stays open.
        *setup.world.reach.lock().unwrap() = ParentReach {
            has_agent,
            main_open: true,
        };
    };
    let id = setup.ask("Which API?", false).unwrap();
    // One tick with no agent is an agent that starts again.
    for there in [true, false, true, false] {
        has_agent(there);
        setup.wait(MINUTE);
        assert!(setup.logged(ESCALATED).is_empty());
    }
    setup.wait(MINUTE);
    assert_escalated(&setup, &id, "parent-no-agent", true);
    assert_eq!(setup.state(&setup.subtask), TaskState::NeedsInput);
    setup.wait(5 * MINUTE);
    assert_eq!(setup.logged(ESCALATED).len(), 1);
}

#[test]
fn a_deadline_passed_while_the_daemon_was_down_escalates_on_the_first_tick() {
    let setup = setup();
    let id = setup.ask("Which API?", false).unwrap();
    let Setup {
        _dir: dir,
        world,
        tasks,
        questions,
        ..
    } = setup;
    questions.stop();
    tasks.close();
    drop((questions, tasks));
    world.time.fetch_add(60 * MINUTE as i64, Ordering::SeqCst);
    let scheduler = Scheduler::manual();
    let (tasks, _questions) = services(&dir, &world, &scheduler);
    scheduler.advance(MINUTE);
    let subtask = id.split('/').next().unwrap();
    let escalated: Vec<StoredEvent> = tasks
        .list_events(subtask)
        .unwrap()
        .into_iter()
        .filter(|stored| stored.event.kind == ESCALATED)
        .collect();
    assert_eq!(escalated.len(), 1);
    assert_eq!(escalated[0].event.payload["reason"], "timeout");
}

#[test]
fn the_first_answer_wins_and_a_later_one_writes_nothing() {
    let setup = setup();
    let id = setup.ask("Which API?", false).unwrap();
    let got = setup.answer(&id, " REST ", By::Parent).unwrap();
    assert_eq!(got, answered(true, "parent"));
    let logged = setup.logged(ANSWERED);
    assert_eq!(
        Value::Object(logged[0].event.payload.clone()),
        json!({ "id": id, "answer": "REST", "by": "parent", "from": setup.parent })
    );
    let got = setup.answer(&id, "gRPC", By::Owner).unwrap();
    assert_eq!(got, answered(false, "parent"));
    assert_eq!(setup.logged(ANSWERED).len(), 1);

    let second = setup.ask("And the port?", false).unwrap();
    let got = setup.answer(&second, "8080", By::Owner).unwrap();
    assert_eq!(got, answered(true, "owner"));
    let logged = setup.logged(ANSWERED);
    assert_eq!(logged[1].event.payload.get("from"), None);
    assert_eq!(logged[1].event.source, "human");
    // A tick after the answer escalates nothing.
    setup.wait(20 * MINUTE);
    assert!(setup.logged(ESCALATED).is_empty());
}

#[test]
fn answers_404_for_a_question_that_is_not_of_a_direct_subtask_and_400_for_a_wrong_length() {
    let setup = setup();
    let id = setup.ask("Which API?", false).unwrap();
    let other = setup
        .tasks
        .create_task(Some(&json!({ "title": "Other" })), &[], true)
        .unwrap()
        .id;
    let parent = &setup.parent;
    for question in [
        "nope".to_string(),
        format!("{}/q0", setup.subtask),
        format!("{}/q9", setup.subtask),
        format!("{other}/q1"),
        format!("{parent}/q1"),
    ] {
        let error = setup.answer(&question, "REST", By::Parent).unwrap_err();
        let expected = format!("No question {question} for {parent}");
        assert_eq!(error.to_string(), expected);
    }
    let error = setup.questions.answer(&other, &id, "REST", By::Parent);
    let error = error.unwrap_err();
    assert_eq!(error.to_string(), format!("No question {id} for {other}"));
    for wrong in ["  ".to_string(), "x".repeat(4001)] {
        let error = setup.answer(&id, &wrong, By::Parent).unwrap_err();
        assert!(matches!(error, QuestionError::Invalid(_)), "{error}");
    }
    let longest = setup.answer(&id, &"x".repeat(4000), By::Parent).unwrap();
    assert!(longest.answered);
}

#[test]
fn a_reply_after_a_timeout_still_counts() {
    let setup = setup();
    let id = setup.ask("Which API?", false).unwrap();
    setup.wait(16 * MINUTE);
    assert_eq!(setup.logged(ESCALATED).len(), 1);
    let got = setup.answer(&id, "REST", By::Parent).unwrap();
    assert_eq!(got, answered(true, "parent"));
}

#[test]
fn the_parent_passes_a_question_on_to_the_owner_once() {
    let setup = setup();
    let id = setup.ask("Which API?", false).unwrap();
    let pass_on = |by: &str| setup.questions.pass_on(by, &id);
    for _ in 0..2 {
        assert_eq!(pass_on(&setup.parent).unwrap(), None);
        assert_escalated(&setup, &id, "parent", true);
    }
    assert_eq!(setup.state(&setup.subtask), TaskState::NeedsInput);
    // The timeout does not escalate it again.
    setup.wait(20 * MINUTE);
    assert_escalated(&setup, &id, "parent", true);
    let got = setup.answer(&id, "REST", By::Owner).unwrap();
    assert_eq!(got, answered(true, "owner"));
    assert_eq!(pass_on(&setup.parent).unwrap().as_deref(), Some("owner"));
    let error = pass_on(&setup.subtask).unwrap_err();
    assert!(matches!(error, QuestionError::NoQuestion { .. }));
}

#[test]
fn a_subtask_that_finished_still_takes_its_answer() {
    for finish in ["done", "cancelled"] {
        let setup = setup();
        let id = setup.ask("Which API?", false).unwrap();
        setup.set_state(&setup.subtask, finish);
        let got = setup.answer(&id, "REST", By::Owner).unwrap();
        assert_eq!(got, answered(true, "owner"));
    }
}

#[path = "questions_resume_tests.rs"]
mod resume;
