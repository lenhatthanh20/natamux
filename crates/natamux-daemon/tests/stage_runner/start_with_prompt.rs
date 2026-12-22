//! `natamux agent start --prompt` on a task that has an agent. Regression tests: the prompt was
//! typed at once, also into a turn, an open dialog or the owner's unsent text, and a paused agent
//! lost its conversation. How the queue types it is in `agents/notices_tests.rs`.

use std::sync::Arc;

use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::stages::start_prompt::Started;
use natamux_proto::stages::schema::{Gate, Stage, StageGroup, StageKind, Step};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::notice_messages::add_messages;
use natamux_stages::notice_terminal::recorded_terminal;
use natamux_stages::notices::Owed;
use serde_json::{Value, json};

use crate::context::{launches_of, payloads_of, report};
use crate::resume_helpers::{ev, lanes_of, script_has};
use crate::shells_come_back::{paused_shell, restart};
use crate::{FakePty, Fixture, expect_submitted};

const PROMPT: &str = "Use the v2 API";

struct AtWork {
    f: Fixture,
    scheduler: Arc<Scheduler>,
    task: Task,
    pty: FakePty,
}

/// A subtask whose agent works on the spec, long after its start.
fn at_work(agent: &str) -> AtWork {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let parent = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    let child = json!({ "title": "Part A", "parentId": parent.id, "agent": agent });
    let child = f.created(child);
    let task = f.with_workspace(&child.id);
    assert_eq!(task.state, TaskState::Running);
    let pty = f.pty(0);
    pty.set_program(Some("node"));
    scheduler.advance(10_000);
    AtWork {
        f,
        scheduler,
        task,
        pty,
    }
}

impl AtWork {
    /// An event of the spec stage.
    fn moved(&self, kind: &str, state: TaskState) {
        let payload = json!({ "stage": "spec", "sessionId": "s-1" });
        ev(&self.f, &self.task.id, "agent", kind, payload);
        assert_eq!(self.f.task(&self.task.id).state, state);
    }

    fn start(&self, by: Option<&str>) -> Result<Started, String> {
        let run = &self.f.runner.run;
        let started = run.start_by(&self.task.id, "claude-code", Some(PROMPT), None, by);
        self.f.settle();
        self.scheduler.advance(1_000);
        started.map_err(|error| error.to_string())
    }

    fn by_parent(&self) -> Result<Started, String> {
        self.start(self.task.parent_id.as_deref())
    }

    fn pasted(&self) -> bool {
        self.pty.written().concat().contains(PROMPT)
    }

    fn messages(&self) -> Vec<Value> {
        payloads_of(&self.f, &self.task.id, "task.messaged")
    }

    /// The prompt waits in the log, and nothing reached the terminal.
    fn expect_queued(&self, started: Result<Started, String>) {
        assert!(started.unwrap().queued);
        assert!(!self.pasted());
        assert_eq!(self.messages().len(), 1);
        assert_eq!(self.messages()[0]["text"], PROMPT);
        assert_eq!(self.f.ptys().len(), 1);
    }

    fn expect_typed(&self, started: Result<Started, String>) {
        assert!(!started.unwrap().queued);
        expect_submitted(&self.pty, PROMPT);
        assert!(self.messages().is_empty());
        assert_eq!(self.f.ptys().len(), 1);
    }

    /// Nothing is typed or kept, and the error says why.
    fn expect_refused(&self, started: Result<Started, String>, why: &str) {
        let error = started.unwrap_err();
        assert!(error.contains(why), "{error}");
        assert!(!self.pasted());
        assert!(self.messages().is_empty());
    }

    fn owner_types(&self, keys: &str) {
        self.f.terminals.input(&self.task.id, "1", None, keys);
    }
}

#[test]
fn queues_the_prompt_of_a_parent_for_the_agent_of_its_subtask() {
    let at = at_work("claude-code");
    at.expect_queued(at.by_parent());
    assert_eq!(at.messages()[0]["by"], "parent");

    let at = at_work("claude-code");
    at.moved("agent.asked", TaskState::NeedsInput);
    at.expect_queued(at.by_parent());

    // The queue types it at once then, by its own checks.
    let at = at_work("claude-code");
    at.moved("agent.finished", TaskState::Idle);
    at.expect_queued(at.by_parent());
}

#[test]
fn signs_the_prompt_an_agent_gives_itself_as_its_own() {
    let at = at_work("claude-code");
    at.expect_queued(at.start(Some(&at.task.id)));
    assert_eq!(at.messages()[0]["by"], "agent");
}

#[test]
fn types_the_prompt_of_a_person_at_once_only_into_an_idle_agent() {
    let at = at_work("claude-code");
    at.moved("agent.finished", TaskState::Idle);
    at.expect_typed(at.start(None));

    let at = at_work("claude-code");
    at.expect_queued(at.start(None));
    assert_eq!(at.messages()[0]["by"], "owner");
}

#[test]
fn queues_the_prompt_of_a_person_behind_their_keys_and_unsent_text() {
    // Unsent text, then an Enter just now.
    for keys in ["half a sen", "\r"] {
        let at = at_work("claude-code");
        at.moved("agent.finished", TaskState::Idle);
        at.owner_types(keys);
        at.expect_queued(at.start(None));
    }
}

#[test]
fn never_answers_an_open_dialog_with_the_prompt_of_a_person() {
    let at = at_work("claude-code");
    at.moved("agent.asked", TaskState::NeedsInput);
    at.expect_refused(at.start(None), "waits for an answer");
}

/// The queue would keep it for ever.
#[test]
fn refuses_the_prompt_of_a_person_for_an_agent_that_never_tells_it_is_idle() {
    let at = at_work("muse");
    at.expect_refused(at.start(None), "cannot tell when it is idle");
}

/// Regression test: the queue typed the prompt into the lane that started last.
#[test]
fn queues_the_prompt_for_the_agent_it_picked_not_for_the_lane_that_started_last() {
    let f = Fixture::new();
    let docs = Stage {
        agent: Some("codex".into()),
        ..Stage::new("write-docs", StageKind::Agent, Gate::Auto)
    };
    f.settings.lock().unwrap().stages = vec![Step::Group(StageGroup {
        id: "build".into(),
        name: None,
        parallel: vec![Stage::new("implement", StageKind::Agent, Gate::Auto), docs],
    })];
    let task = f.implementing("build");
    let starts = payloads_of(&f, &task.id, "stage.started");
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[0]["terminal"], "1");
    assert_ne!(starts[1]["terminal"], "1");
    let ended = json!({ "stage": "write-docs" });
    ev(&f, &task.id, "agent", "agent.finished", ended);
    assert_eq!(f.task(&task.id).lanes["write-docs"], "idle");

    let run = &f.runner.run;
    let started = run.start_by(&task.id, "claude-code", Some(PROMPT), None, None);

    assert!(started.unwrap().queued);
    let events = f.tasks.list_events(&task.id).unwrap();
    let mut owed = Owed::default();
    add_messages(&mut owed, &task, &events);
    let recorded = recorded_terminal(&events, &[], &owed);
    assert_eq!(recorded.as_deref(), Some("1"));
}

/// The prompt went to the agent that the picked one was to take the place of.
#[test]
fn queues_the_prompt_for_another_agent_picked_for_a_stage_that_stopped() {
    for (kind, state, gone) in [
        ("agent.failed", TaskState::Failed, false),
        ("agent.failed", TaskState::Failed, true),
        ("agent.finished", TaskState::Idle, false),
        ("agent.asked", TaskState::NeedsInput, false),
    ] {
        let at = at_work("claude-code");
        let id = at.task.id.as_str();
        at.moved(kind, state);
        if gone {
            at.f.terminals.close(id);
        }

        let run = &at.f.runner.run;
        let started = run.start_by(id, "codex", Some(PROMPT), None, None);

        let started = started.unwrap();
        assert!(started.queued && started.new_agent, "{kind}");
        assert_eq!(started.task.state, TaskState::Running, "{kind}");
        assert!(at.pty.killed() && !at.pasted(), "{kind}");
        let script = at.f.launch_script(id, "1");
        assert!(script.starts_with("codex "), "{kind}: {script}");
        assert!(script.contains("Task: Part A"), "{kind}: {script}");
        assert!(!script.contains(PROMPT), "{kind}: {script}");
        assert_eq!(at.messages().len(), 1, "{kind}");
        assert_eq!(at.messages()[0]["terminal"], "1", "{kind}");
        assert_eq!(launches_of(&at.f, id, "codex").len(), 1, "{kind}");
    }
}

/// One agent gets the prompt, so a pick does not take the other stages of a group.
#[test]
fn a_pick_with_a_prompt_for_an_agent_at_work_leaves_the_stopped_stage_beside_it() {
    let f = Fixture::new();
    let task = f.implementing("build");
    let ended = json!({ "stage": "test-spec" });
    ev(&f, &task.id, "agent", "agent.finished", ended);

    let run = &f.runner.run;
    let started = run.start_by(&task.id, "codex", Some(PROMPT), None, None);

    let started = started.unwrap();
    assert!(started.queued && !started.new_agent);
    assert_eq!(f.task(&task.id).lanes["test-spec"], "idle");
    assert!(launches_of(&f, &task.id, "codex").is_empty());
    let messages = payloads_of(&f, &task.id, "task.messaged");
    assert_eq!(messages[0]["terminal"], "1");
}

/// Terminal 1 keeps the agent of a stage that is done. It got the prompt, and the pick was lost.
#[test]
fn a_pick_with_a_prompt_passes_by_the_agent_of_a_stage_that_is_done() {
    let f = Fixture::new();
    let task = f.implementing("build");
    let id = task.id.as_str();
    for pty in f.ptys() {
        pty.set_program(Some("node"));
    }
    report(&f, id, "1");
    f.settle();
    let failed = json!({ "stage": "test-spec", "sessionId": "s-2" });
    ev(&f, id, "agent", "agent.failed", failed);
    let lanes = json!({ "implement": "done", "test-spec": "failed" });
    assert_eq!(lanes_of(&f, id), lanes);
    assert!(f.runner.run.agent_runs(id, "1"));

    let run = &f.runner.run;
    let started = run.start_by(id, "codex", Some(PROMPT), None, None);

    let started = started.unwrap();
    assert!(started.queued && started.new_agent);
    assert!(f.launch_script(id, "2").starts_with("codex "));
    assert!(f.runner.run.agent_runs(id, "1"));

    // Codex works now, and gets the next prompt too.
    let started = run.start_by(id, "codex", Some(PROMPT), None, None);

    let started = started.unwrap();
    assert!(started.queued && !started.new_agent);
    assert_eq!(launches_of(&f, id, "codex").len(), 1);
    let messages = payloads_of(&f, id, "task.messaged");
    assert_eq!(messages.len(), 2);
    assert!(messages.iter().all(|message| message["terminal"] == "2"));
    let typed = |pty: &FakePty| pty.written().concat().contains(PROMPT);
    assert!(!f.ptys().iter().any(typed));
}

/// The pick took both stages, and the prompt was lost when the first one was not up yet.
#[test]
fn a_pick_with_a_prompt_takes_one_stage_when_no_agent_of_the_group_is_left() {
    let f = Fixture::new();
    let task = f.implementing("build");
    let id = task.id.as_str();
    for stage in ["implement", "test-spec"] {
        let failed = json!({ "stage": stage, "sessionId": "s-1" });
        ev(&f, id, "agent", "agent.failed", failed);
    }
    f.terminals.close(id);

    let run = &f.runner.run;
    let started = run.start_by(id, "codex", Some(PROMPT), None, None);

    let started = started.unwrap();
    assert!(started.queued && started.new_agent);
    let lanes = json!({ "implement": "failed", "test-spec": "running" });
    assert_eq!(lanes_of(&f, id), lanes);
    assert_eq!(launches_of(&f, id, "codex").len(), 1);
    let messages = payloads_of(&f, id, "task.messaged");
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["terminal"], "2");
}

/// The queue types nothing into a failed stage, and its agent waits at its prompt.
#[test]
fn types_the_prompt_into_a_failed_stage_at_once() {
    let at = at_work("claude-code");
    at.moved("agent.failed", TaskState::Failed);
    at.expect_typed(at.by_parent());

    let at = at_work("claude-code");
    at.moved("agent.failed", TaskState::Failed);
    at.owner_types("half a sen");
    at.expect_refused(at.by_parent(), "unsent text");
}

#[test]
fn wakes_a_paused_agent_on_its_session_with_the_prompt() {
    for by_parent in [false, true] {
        let mut at = at_work("claude-code");
        at.moved("agent.finished", TaskState::Idle);
        let list = [paused_shell("1", "claude-code", "s-1")];
        restart(&mut at.f, &at.task.id, &list);

        let started = if by_parent {
            at.by_parent()
        } else {
            at.start(None)
        };

        assert!(!started.unwrap().queued);
        assert!(script_has(&at.f, &at.task.id, "1", "--resume 's-1'"));
        assert!(script_has(&at.f, &at.task.id, "1", PROMPT));
        assert!(at.messages().is_empty());
    }
}
