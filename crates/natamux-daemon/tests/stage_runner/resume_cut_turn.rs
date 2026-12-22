//! A restart cuts the turn of an agent: the agent comes back at its prompt, the stage waits for
//! the owner, and only Resume tells the agent to go on.

use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::stages::cut_turns::{CUT_PROMPT, LOST_WORK_PROMPT};
use natamux_daemon::stages::picked_agent::OTHER_AGENT_NOTE;
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Value, json};

use crate::resume_restart::*;
use crate::{FakePty, Fixture, expect_submitted};

fn resume_all(f: &Fixture) {
    f.runner.run.resume_agents();
    f.settle();
}

/// How long after its shell starts an agent may still load, in ms.
const AGENT_START_MS: u64 = 10_000;

/// The agent works on the spec, in a turn after one that reported its session.
fn at_work(f: &Fixture) -> Task {
    let task = waiting_after_restart(f, json!({ "sessionId": "s-1" }), "claude-code");
    let payload = json!({ "stage": "spec", "sessionId": "s-1" });
    ev(f, &task.id, "agent", "agent.resumed", payload);
    f.task(&task.id)
}

/// The agent is back in a new shell, at its prompt.
fn back(f: &Fixture) -> FakePty {
    resume_all(f);
    let pty = last_pty(f);
    pty.set_program(Some("node"));
    pty
}

/// The agent had the time to come up.
fn come_up(f: &Fixture, scheduler: &Scheduler) {
    scheduler.advance(AGENT_START_MS);
    f.settle();
    // The Enter follows the paste.
    scheduler.advance(1_000);
}

fn cuts(f: &Fixture, id: &str) -> Vec<Value> {
    f.events(id)
        .into_iter()
        .filter(|(kind, _)| kind == "agent.interrupted")
        .map(|(_, payload)| payload)
        .collect()
}

#[test]
fn asks_for_you_and_types_the_prompt_only_after_resume_once_the_agent_is_up() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = at_work(&f);
    assert_eq!(task.state, TaskState::Running);

    let pty = back(&f);
    come_up(&f, &scheduler);

    assert_eq!(f.task(&task.id).state, TaskState::NeedsInput);
    let expected = json!({ "stage": "spec", "terminal": "1" });
    assert_eq!(cuts(&f, &task.id), [expected]);
    let asked = f.last_of(&task.id, "agent.asked").unwrap();
    assert_eq!(asked.source, "system");
    assert_eq!(asked.payload["reason"], "agent.interrupted");
    assert!(!pty.written().concat().contains("\x1b[200~"));

    // Twice, as a quick double click sends it.
    resume(&f, &task.id, json!({}));
    resume(&f, &task.id, json!({}));

    assert_eq!(f.task(&task.id).state, TaskState::Running);
    expect_submitted_once(&pty, &scheduler, CUT_PROMPT);
}

fn expect_submitted_once(pty: &FakePty, scheduler: &Scheduler, prompt: &str) {
    scheduler.advance(1_000);
    expect_submitted(pty, prompt);
    let typed = pty.written().concat();
    assert_eq!(typed.matches(prompt).count(), 1, "{typed}");
}

// Keys typed while the agent loads are lost.
#[test]
fn holds_the_prompt_while_the_agent_still_loads() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = at_work(&f);
    let pty = back(&f);

    resume(&f, &task.id, json!({}));
    assert!(!pty.written().concat().contains(CUT_PROMPT));

    come_up(&f, &scheduler);
    expect_submitted_once(&pty, &scheduler, CUT_PROMPT);
}

#[test]
fn types_nothing_when_the_agent_went_on_before_it_was_ready() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = at_work(&f);
    let pty = back(&f);
    resume(&f, &task.id, json!({}));

    let payload = json!({ "stage": "spec", "sessionId": "s-1" });
    ev(&f, &task.id, "agent", "agent.finished", payload);
    come_up(&f, &scheduler);

    assert!(!pty.written().concat().contains("\x1b[200~"));
}

#[test]
fn says_that_the_background_work_is_gone() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = at_work(&f);
    let payload = json!({ "stage": "spec", "waitingFor": ["Bash: make test"] });
    ev(&f, &task.id, "agent", "agent.waiting", payload);

    let pty = back(&f);
    come_up(&f, &scheduler);

    let now = f.task(&task.id);
    assert_eq!(now.state, TaskState::NeedsInput);
    assert!(now.background_since.is_none());
    assert_eq!(cuts(&f, &task.id)[0]["background"], true);
    let asked = f.last_of(&task.id, "agent.asked").unwrap();
    let message = asked.payload["message"].as_str().unwrap();
    assert!(message.contains("background work"), "{message}");

    resume(&f, &task.id, json!({}));
    expect_submitted_once(&pty, &scheduler, LOST_WORK_PROMPT);
}

#[test]
fn tells_the_lanes_of_a_group_apart() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = build_after_restart(&f);
    let before = f.ptys().len();
    for (stage, session) in [("test-spec", "s-2"), ("implement", "s-1")] {
        let payload = json!({ "stage": stage, "sessionId": session });
        ev(&f, &task.id, "agent", "agent.resumed", payload);
    }
    let payload = json!({ "stage": "implement", "waitingFor": ["Bash: make test"] });
    ev(&f, &task.id, "agent", "agent.waiting", payload);

    resume_all(&f);

    let lanes = json!({ "implement": "needs-input", "test-spec": "needs-input" });
    assert_eq!(lanes_of(&f, &task.id), lanes);
    let lost: Vec<(Value, bool)> = cuts(&f, &task.id)
        .into_iter()
        .map(|cut| (cut["stage"].clone(), cut["background"] == true))
        .collect();
    assert_eq!(lost.len(), 2);
    assert!(lost.contains(&(json!("implement"), true)));
    assert!(lost.contains(&(json!("test-spec"), false)));

    // The Resume of a stage card names its stage, and only its terminal gets a prompt.
    let came_back = f.ptys().split_off(before);
    assert_eq!(came_back.len(), 2);
    for pty in &came_back {
        pty.set_program(Some("node"));
    }
    come_up(&f, &scheduler);
    let pty_of = |script: String| {
        let ran = |pty: &&FakePty| pty.written().concat().contains(&script);
        came_back.iter().find(ran).cloned().unwrap()
    };
    let implement = pty_of(format!("agent-launch-{}.sh", task.id));
    let test_spec = pty_of(format!("agent-launch-{}-2.sh", task.id));

    resume(&f, &task.id, json!({ "stage": "implement" }));
    expect_submitted_once(&implement, &scheduler, LOST_WORK_PROMPT);
    let lanes = json!({ "implement": "running", "test-spec": "needs-input" });
    assert_eq!(lanes_of(&f, &task.id), lanes);
    assert!(!test_spec.written().concat().contains("\x1b[200~"));

    resume(&f, &task.id, json!({ "stage": "test-spec" }));
    expect_submitted_once(&test_spec, &scheduler, CUT_PROMPT);
    let lanes = json!({ "implement": "running", "test-spec": "running" });
    assert_eq!(lanes_of(&f, &task.id), lanes);
    let typed = implement.written().concat();
    assert_eq!(typed.matches("\x1b[200~").count(), 1, "{typed}");
}

/// The owner types in the agent's terminal.
fn type_in(f: &Fixture, id: &str, data: &str) {
    f.terminals.input(id, "1", None, data);
}

// The hook of that prompt logs nothing: the stage runs since the click.
#[test]
fn types_nothing_when_you_sent_the_agent_a_line_before_it_was_ready() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = at_work(&f);
    let pty = back(&f);
    resume(&f, &task.id, json!({}));

    scheduler.advance(1_000);
    type_in(&f, &task.id, "Run the tests first\r");
    come_up(&f, &scheduler);
    come_up(&f, &scheduler);

    assert!(!pty.written().concat().contains(CUT_PROMPT));
}

// The paste would join the text, and its Enter would send both.
#[test]
fn holds_the_prompt_while_your_text_is_not_sent() {
    for up in [false, true] {
        let scheduler = Scheduler::manual();
        let f = Fixture::on(scheduler.clone());
        let task = at_work(&f);
        let pty = back(&f);
        if up {
            come_up(&f, &scheduler);
            type_in(&f, &task.id, "Run the");
            resume(&f, &task.id, json!({}));
        } else {
            resume(&f, &task.id, json!({}));
            type_in(&f, &task.id, "Run the");
        }

        come_up(&f, &scheduler);
        come_up(&f, &scheduler);
        assert!(!pty.written().concat().contains(CUT_PROMPT), "up: {up}");

        // Ctrl-U deletes the line.
        type_in(&f, &task.id, "\x15");
        come_up(&f, &scheduler);
        come_up(&f, &scheduler);
        expect_submitted_once(&pty, &scheduler, CUT_PROMPT);
    }
}

// The app sends these as input: a focus report, and the colour that an agent asks for as it loads.
#[test]
fn types_the_prompt_after_input_that_is_not_your_typing() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = at_work(&f);
    let pty = back(&f);
    resume(&f, &task.id, json!({}));

    scheduler.advance(1_000);
    type_in(&f, &task.id, "\x1b[I\x1b]11;rgb:1e1e/1e1e/1e1e\x1b\\");
    come_up(&f, &scheduler);

    expect_submitted_once(&pty, &scheduler, CUT_PROMPT);
}

// Its agent is done: a wait for the owner would refuse the result of the check.
#[test]
fn leaves_a_stage_that_waits_for_ci_running() {
    for kind in ["stage.ci-started", "stage.ci-approval-needed"] {
        let f = Fixture::new();
        let task = at_work(&f);
        let payload = json!({ "stage": "spec" });
        f.runner.run.record(&task.id, kind, payload).unwrap();

        resume_all(&f);

        assert!(script_has(&f, &task.id, "1", "--resume 's-1'"), "{kind}");
        assert_eq!(f.task(&task.id).state, TaskState::Running, "{kind}");
        assert!(cuts(&f, &task.id).is_empty(), "{kind}");
    }
}

#[test]
fn starts_an_agent_that_is_gone_again_with_the_prompt() {
    let f = Fixture::new();
    let task = at_work(&f);
    resume_all(&f);
    f.terminals.close(&task.id);

    resume(&f, &task.id, json!({}));

    assert_eq!(f.task(&task.id).state, TaskState::Running);
    assert!(script_has(&f, &task.id, "1", "--resume 's-1'"));
    assert!(script_has(&f, &task.id, "1", CUT_PROMPT));
}

#[test]
fn asks_once_over_two_restarts_and_still_types_the_prompt() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = at_work(&f);
    resume_all(&f);
    f.terminals.close(&task.id);

    let pty = back(&f);
    come_up(&f, &scheduler);
    assert_eq!(cuts(&f, &task.id).len(), 1);

    resume(&f, &task.id, json!({}));
    expect_submitted_once(&pty, &scheduler, CUT_PROMPT);
}

// The person typed to the agent, and it asked something since: an Enter would answer its menu.
#[test]
fn types_nothing_when_the_agent_asked_something_since() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = at_work(&f);
    let pty = back(&f);
    come_up(&f, &scheduler);
    let payload = json!({ "stage": "spec", "sessionId": "s-1" });
    ev(&f, &task.id, "agent", "agent.resumed", payload.clone());
    ev(&f, &task.id, "agent", "agent.asked", payload);

    resume(&f, &task.id, json!({}));

    assert!(!pty.written().concat().contains("\x1b[200~"));
}

// The turn was cut for the agent before: the picked one gets the stage prompt.
#[test]
fn another_agent_picked_after_the_cut_starts_with_the_stage_prompt() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = at_work(&f);
    let claude = back(&f);
    come_up(&f, &scheduler);
    assert_eq!(f.task(&task.id).state, TaskState::NeedsInput);

    let run = &f.runner.run;
    run.start_by_hand(&task.id, "codex", None, None).unwrap();
    f.settle();
    come_up(&f, &scheduler);

    assert_eq!(f.task(&task.id).state, TaskState::Running);
    assert!(claude.killed());
    let script = f.launch_script(&task.id, "1");
    assert!(script.starts_with("codex "), "{script}");
    assert!(script.contains(OTHER_AGENT_NOTE), "{script}");
    assert!(!script.contains(CUT_PROMPT), "{script}");
    for pty in [claude, last_pty(&f)] {
        assert!(!pty.written().concat().contains(CUT_PROMPT));
    }
}

#[test]
fn a_picked_agent_whose_turn_was_cut_comes_back_and_goes_on_after_resume() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = at_work(&f);
    let failed = json!({ "stage": "spec", "sessionId": "s-1" });
    ev(&f, &task.id, "agent", "agent.failed", failed);
    let run = &f.runner.run;
    run.start_by_hand(&task.id, "codex", None, None).unwrap();
    f.settle();
    let session = json!({ "stage": "spec", "sessionId": "x-1" });
    ev(&f, &task.id, "agent", "agent.resumed", session);
    f.terminals.close(&task.id);

    let codex = back(&f);
    come_up(&f, &scheduler);

    let script = f.launch_script(&task.id, "1");
    assert!(script.starts_with("codex resume "), "{script}");
    assert_eq!(f.task(&task.id).state, TaskState::NeedsInput);

    resume(&f, &task.id, json!({}));
    expect_submitted_once(&codex, &scheduler, CUT_PROMPT);
}
