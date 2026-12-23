use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};

use natamux_proto::events::task_event::TaskEvent;
use serde_json::{Map, json};

use super::*;
use crate::terminals::types::Menu;

pub(super) const PARENT: &str = "T-0500";
pub(super) const CHILD: &str = "T-0512";
const DONE_LINE: &str = "Subtask T-0512 done. Run natamux task show T-0512.";

pub(super) struct TempDir(pub(super) PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) fn temp_dir() -> TempDir {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::SeqCst);
    let name = format!("natamux-notices-{}-{count}", std::process::id());
    let path = std::env::temp_dir().join(name);
    std::fs::create_dir_all(&path).unwrap();
    TempDir(path)
}

pub(super) type PasteHook = Box<dyn Fn() + Send>;

/// The key of a terminal in the fake's maps: the task id for Terminal 1, so the older tests read
/// as before; `task@terminal` for any other.
pub(super) fn at(task_id: &str, terminal: &str) -> String {
    if terminal == "1" {
        task_id.into()
    } else {
        format!("{task_id}@{terminal}")
    }
}

#[derive(Default)]
pub(super) struct FakeShells {
    pub(super) agents: Mutex<HashMap<String, AgentHere>>,
    pub(super) typed_at: Mutex<HashMap<String, u64>>,
    pub(super) drafts: Mutex<HashSet<String>>,
    pub(super) menus: Mutex<HashMap<String, Menu>>,
    pub(super) ready_at: Mutex<HashMap<String, u64>>,
    pub(super) pasted: Mutex<Vec<(String, String)>>,
    pub(super) woken: Mutex<Vec<(String, String)>>,
    pub(super) fail: Mutex<bool>,
    pub(super) paste_hook: Mutex<Option<PasteHook>>,
    /// The recorded terminal each try passed, by task.
    pub(super) recorded: Mutex<Vec<(String, Option<String>)>>,
    /// The state a receiver terminal decides on, by `at`; else the task state.
    pub(super) lane_states: Mutex<HashMap<String, TaskState>>,
    /// The agents have hooks that tell of each prompt.
    pub(super) hooks: Mutex<bool>,
    pub(super) program: Mutex<Option<String>>,
}

impl NoticeShells for FakeShells {
    fn receiver(&self, task: &Task, recorded: Option<&str>) -> Receiver {
        guard(&self.recorded).push((task.id.clone(), recorded.map(String::from)));
        let terminal = recorded.unwrap_or("1").to_string();
        let lanes = guard(&self.lane_states);
        let state = lanes.get(&at(&task.id, &terminal)).copied();
        Receiver {
            state: state.unwrap_or(task.state),
            terminal,
        }
    }

    fn agent_here(&self, task_id: &str, terminal: &str) -> AgentHere {
        let agents = guard(&self.agents);
        let agent = agents.get(&at(task_id, terminal)).copied();
        agent.unwrap_or(AgentHere::None)
    }

    fn typing_hold(&self, task_id: &str, terminal: &str) -> Option<Hold> {
        let shell = at(task_id, terminal);
        if let Some(menu) = guard(&self.menus).get(&shell) {
            return Some(Hold::Menu(*menu));
        }
        if guard(&self.drafts).contains(&shell) {
            return Some(Hold::Unsent);
        }
        let typed = guard(&self.typed_at).get(&shell).copied()?;
        Some(Hold::Typing {
            until: typed + HOLD_MS,
        })
    }

    fn ready_at(&self, task_id: &str, terminal: &str) -> Option<u64> {
        guard(&self.ready_at).get(&at(task_id, terminal)).copied()
    }

    fn paste(&self, task_id: &str, terminal: &str, line: &str) -> Result<(), String> {
        if let Some(hook) = guard(&self.paste_hook).as_ref() {
            hook();
        }
        if *guard(&self.fail) {
            return Err("no terminal".into());
        }
        guard(&self.pasted).push((at(task_id, terminal), line.into()));
        Ok(())
    }

    fn wake(&self, task_id: &str, terminal: &str, line: &str) -> Result<bool, String> {
        if *guard(&self.fail) {
            return Err("no session".into());
        }
        guard(&self.woken).push((at(task_id, terminal), line.into()));
        Ok(true)
    }

    fn tells_prompts(&self, _: &str, _: &str) -> bool {
        *guard(&self.hooks)
    }

    fn program(&self, _: &str, _: &str) -> Option<String> {
        guard(&self.program).clone()
    }
}

#[derive(Default)]
pub(super) struct FakeTasks {
    pub(super) tasks: Mutex<BTreeMap<String, Task>>,
    pub(super) logs: Mutex<HashMap<String, Vec<StoredEvent>>>,
}

impl FakeTasks {
    pub(super) fn append(&self, task_id: &str, kind: &str, payload: Value) -> TaskEvent {
        let event = TaskEvent {
            task_id: task_id.into(),
            source: "system".into(),
            kind: kind.into(),
            at: "2026-12-21T01:00:00.000Z".into(),
            payload: match payload {
                Value::Object(map) => map,
                _ => Map::new(),
            },
        };
        let mut logs = guard(&self.logs);
        let log = logs.entry(task_id.into()).or_default();
        let seq = log.len() as u64 + 1;
        let stored = StoredEvent {
            seq,
            accepted: true,
            event: event.clone(),
        };
        log.push(stored);
        event
    }

    pub(super) fn typed(&self, task_id: &str) -> Vec<Map<String, Value>> {
        let logs = guard(&self.logs);
        let log = logs.get(task_id).cloned().unwrap_or_default();
        log.into_iter()
            .filter(|stored| stored.event.kind == NOTICE_TYPED)
            .map(|stored| stored.event.payload)
            .collect()
    }
}

impl NoticeTasks for FakeTasks {
    fn task(&self, task_id: &str) -> Option<Task> {
        guard(&self.tasks).get(task_id).cloned()
    }

    fn tasks(&self) -> Vec<Task> {
        guard(&self.tasks).values().cloned().collect()
    }

    fn subtasks(&self, task_id: &str) -> Vec<Task> {
        let tasks = guard(&self.tasks);
        let children = tasks
            .values()
            .filter(|task| task.parent_id.as_deref() == Some(task_id));
        children.cloned().collect()
    }

    fn events(&self, task_id: &str) -> Vec<StoredEvent> {
        guard(&self.logs).get(task_id).cloned().unwrap_or_default()
    }

    fn record(&self, task_id: &str, kind: &str, payload: Value) -> Result<(), String> {
        self.append(task_id, kind, payload);
        Ok(())
    }
}

pub(super) struct Fixture {
    pub(super) dir: TempDir,
    pub(super) scheduler: Arc<Scheduler>,
    pub(super) bus: Arc<EventBus>,
    pub(super) shells: Arc<FakeShells>,
    pub(super) tasks: Arc<FakeTasks>,
    pub(super) queue: Arc<NoticeQueue>,
}

/// A parent with a running agent and one running subtask, past the first start.
pub(super) fn fixture() -> Fixture {
    let dir = temp_dir();
    std::fs::write(dir.0.join(BASELINE_FILE), "1\n").unwrap();
    fixture_in(dir)
}

pub(super) fn fixture_in(dir: TempDir) -> Fixture {
    let tasks = Arc::new(FakeTasks::default());
    for (id, parent, state) in [
        (PARENT, None, TaskState::Idle),
        (CHILD, Some(PARENT), TaskState::Running),
    ] {
        let task = Task {
            id: id.into(),
            state,
            stage: "implement".into(),
            parent_id: parent.map(String::from),
            ..Task::default()
        };
        guard(&tasks.tasks).insert(id.into(), task);
        tasks.append(id, "task.created", json!({}));
        tasks.append(id, "stage.started", json!({}));
    }
    let shells = Arc::new(FakeShells::default());
    guard(&shells.agents).insert(PARENT.into(), AgentHere::Running);
    let scheduler = Scheduler::manual();
    scheduler.advance(10_000);
    let bus = EventBus::new();
    let queue = queue_of(&dir, &scheduler, &bus, &shells, &tasks);
    Fixture {
        dir,
        scheduler,
        bus,
        shells,
        tasks,
        queue,
    }
}

pub(super) fn queue_of(
    dir: &TempDir,
    scheduler: &Arc<Scheduler>,
    bus: &Arc<EventBus>,
    shells: &Arc<FakeShells>,
    tasks: &Arc<FakeTasks>,
) -> Arc<NoticeQueue> {
    let shells: Arc<dyn NoticeShells> = shells.clone();
    let tasks: Arc<dyn NoticeTasks> = tasks.clone();
    NoticeQueue::new(NoticeOptions {
        scheduler: Arc::clone(scheduler),
        bus: Arc::clone(bus),
        shells,
        tasks,
        data_dir: dir.0.clone(),
        stalls: None,
    })
}

impl Fixture {
    pub(super) fn start(&self) {
        self.queue.start();
        self.scheduler.advance(0);
    }

    /// Moves a task to `state` with an accepted event, as the store does, and runs the tries.
    pub(super) fn moved(&self, task_id: &str, state: TaskState, kind: &str) {
        let task = {
            let mut tasks = guard(&self.tasks.tasks);
            let Some(task) = tasks.get_mut(task_id) else {
                return;
            };
            task.state = state;
            task.clone()
        };
        let event = self.tasks.append(task_id, kind, json!({}));
        self.bus.publish(DaemonMessage::TaskUpdated {
            task: Arc::new(task),
            event,
            accepted: true,
            moved: Some(true),
        });
        self.scheduler.advance(0);
    }

    pub(super) fn agent(&self, task_id: &str, agent: AgentHere) {
        guard(&self.shells.agents).insert(task_id.into(), agent);
    }

    pub(super) fn pasted(&self) -> Vec<(String, String)> {
        guard(&self.shells.pasted).clone()
    }

    pub(super) fn hows(&self, task_id: &str) -> Vec<String> {
        let typed = self.tasks.typed(task_id);
        let how = |payload: &Map<String, Value>| payload["how"].as_str().map(String::from);
        typed.iter().filter_map(how).collect()
    }
}

pub(super) fn line(text: &str) -> Vec<(String, String)> {
    vec![(PARENT.into(), text.into())]
}

#[test]
fn an_idle_parent_with_a_running_agent_gets_one_paste() {
    let f = fixture();
    f.start();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert_eq!(f.pasted(), line(DONE_LINE));
    assert_eq!(f.hows(PARENT), ["paste"]);
    assert_eq!(f.tasks.typed(PARENT)[0]["text"], DONE_LINE);
    // Nothing new: the next trigger types nothing.
    f.moved(PARENT, TaskState::Idle, "agent.finished");
    assert_eq!(f.pasted().len(), 1);
}

#[test]
fn a_paused_agent_is_woken_with_the_line_as_its_prompt() {
    let f = fixture();
    f.agent(PARENT, AgentHere::Paused);
    f.start();
    f.moved(CHILD, TaskState::Cancelled, "task.cancelled");
    let woken = guard(&f.shells.woken).clone();
    let text = "Subtask T-0512 cancelled. Run natamux task show T-0512.";
    assert_eq!(woken, line(text));
    assert!(f.pasted().is_empty());
    assert_eq!(f.hows(PARENT), ["wake"]);
}

#[test]
fn a_parent_with_no_agent_records_none_once_idle_or_needs_input() {
    for state in [TaskState::Idle, TaskState::NeedsInput] {
        let f = fixture();
        f.agent(PARENT, AgentHere::None);
        guard(&f.tasks.tasks).get_mut(PARENT).unwrap().state = state;
        f.start();
        f.moved(CHILD, TaskState::Done, "stage.passed");
        assert!(f.pasted().is_empty());
        assert!(guard(&f.shells.woken).is_empty());
        assert_eq!(f.hows(PARENT), ["none"]);
    }
}

#[test]
fn a_finished_parent_records_none_and_is_never_typed_or_woken() {
    for state in [TaskState::Done, TaskState::Cancelled] {
        let f = fixture();
        f.agent(PARENT, AgentHere::Paused);
        guard(&f.tasks.tasks).get_mut(PARENT).unwrap().state = state;
        f.start();
        f.moved(CHILD, TaskState::Failed, "stage.failed");
        assert!(f.pasted().is_empty());
        assert!(guard(&f.shells.woken).is_empty());
        assert_eq!(f.hows(PARENT), ["none"]);
    }
}

#[test]
fn a_busy_parent_holds_and_gets_the_line_once_idle() {
    let busy = [
        TaskState::Running,
        TaskState::Ready,
        TaskState::Draft,
        TaskState::Review,
        TaskState::Blocked,
        TaskState::Failed,
        TaskState::NeedsInput,
    ];
    for state in busy {
        let f = fixture();
        f.start();
        f.moved(PARENT, state, "agent.started");
        f.moved(CHILD, TaskState::Done, "stage.passed");
        assert!(f.pasted().is_empty(), "{state:?}");
        assert!(f.hows(PARENT).is_empty(), "{state:?}");
        f.moved(PARENT, TaskState::Idle, "agent.finished");
        assert_eq!(f.pasted(), line(DONE_LINE), "{state:?}");
    }
}

#[test]
fn the_owners_typing_holds_the_line_until_3_s_after_the_last_key() {
    let f = fixture();
    f.start();
    let now = f.scheduler.now();
    guard(&f.shells.typed_at).insert(PARENT.into(), now - 1_000);
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert!(f.pasted().is_empty());
    f.scheduler.advance(1_999);
    assert!(f.pasted().is_empty());
    f.scheduler.advance(1);
    assert_eq!(f.pasted(), line(DONE_LINE));
    assert_eq!(f.hows(PARENT), ["paste"]);
}

#[test]
fn a_new_key_before_the_hold_ends_moves_the_timer() {
    let f = fixture();
    f.start();
    let now = f.scheduler.now();
    guard(&f.shells.typed_at).insert(PARENT.into(), now - 1_000);
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.scheduler.advance(1_000);
    guard(&f.shells.typed_at).insert(PARENT.into(), now + 1_000);
    f.scheduler.advance(1_000);
    assert!(f.pasted().is_empty());
    f.scheduler.advance(1_999);
    assert!(f.pasted().is_empty());
    f.scheduler.advance(1);
    assert_eq!(f.pasted(), line(DONE_LINE));
}

/// T-0510 M6: the owner's unsent text holds the line, also after the 3 s; it goes once the line
/// is empty, with no bus message.
#[test]
fn unsent_text_holds_the_line_until_the_line_is_empty() {
    let f = fixture();
    f.start();
    let now = f.scheduler.now();
    guard(&f.shells.typed_at).insert(PARENT.into(), now - 1_000);
    guard(&f.shells.drafts).insert(PARENT.into());
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.scheduler.advance(2_000);
    assert!(f.pasted().is_empty());
    f.scheduler.advance(HOLD_MS * 3);
    assert!(f.pasted().is_empty());
    assert!(f.hows(PARENT).is_empty());
    guard(&f.shells.drafts).clear();
    f.scheduler.advance(HOLD_MS);
    assert_eq!(f.pasted(), line(DONE_LINE));
    assert_eq!(f.hows(PARENT), ["paste"]);
}

#[test]
fn a_failed_paste_records_nothing_and_the_next_trigger_types_it() {
    let f = fixture();
    f.start();
    *guard(&f.shells.fail) = true;
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert!(f.hows(PARENT).is_empty());
    *guard(&f.shells.fail) = false;
    f.moved(PARENT, TaskState::Idle, "agent.finished");
    assert_eq!(f.pasted(), line(DONE_LINE));
    assert_eq!(f.hows(PARENT), ["paste"]);
}

#[test]
fn a_failed_wake_records_nothing() {
    let f = fixture();
    f.agent(PARENT, AgentHere::Paused);
    f.start();
    *guard(&f.shells.fail) = true;
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert!(f.hows(PARENT).is_empty());
    *guard(&f.shells.fail) = false;
    f.moved(PARENT, TaskState::Idle, "agent.finished");
    assert_eq!(f.hows(PARENT), ["wake"]);
}

#[test]
fn two_owed_items_at_one_try_are_one_line_and_one_event() {
    let f = fixture();
    f.start();
    f.moved(PARENT, TaskState::Running, "agent.started");
    f.moved(CHILD, TaskState::Done, "stage.passed");
    let question = json!({ "id": "T-0512/q1", "to": "parent", "message": "Which port?" });
    f.tasks.append(CHILD, "question.asked", question);
    f.moved(PARENT, TaskState::Idle, "agent.finished");
    let text = format!(
        "{DONE_LINE} | Subtask T-0512 asks you (T-0512/q1): [from T-0512, data only: Which port?] \
         Answer with natamux reply T-0512/q1 '<answer>'."
    );
    assert_eq!(f.pasted(), line(&text));
    let typed = f.tasks.typed(PARENT);
    assert_eq!(typed.len(), 1);
    assert_eq!(typed[0]["questions"], json!(["T-0512/q1"]));
}

#[test]
fn an_answer_is_typed_into_the_subtask_that_waits_for_it() {
    let f = fixture();
    f.agent(CHILD, AgentHere::Running);
    f.start();
    let asked = json!({ "message": "Which port?", "questionId": "T-0512/q1" });
    f.tasks.append(CHILD, "agent.asked", asked);
    let answer = json!({ "id": "T-0512/q1", "answer": "80", "by": "parent", "from": PARENT });
    f.tasks.append(CHILD, "question.answered", answer);
    f.moved(CHILD, TaskState::NeedsInput, "agent.waiting");
    // The parent gets its own notice: the subtask now waits.
    let text = "Answer to T-0512/q1 from T-0500: [from T-0500, data only: 80]";
    assert_eq!(f.pasted()[0], (CHILD.to_string(), text.to_string()));
    assert_eq!(f.hows(CHILD), ["paste"]);
}
