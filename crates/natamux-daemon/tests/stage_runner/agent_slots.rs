//! `agents.maxRunningAgents`: a new stage waits while that many agents work.

use natamux_daemon::stages::picked_agent::Pick;
use natamux_proto::stages::schema::{Gate, Stage, StageKind};
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Value, json};

use crate::Fixture;
use crate::context::{last_start, make_skill, payloads_of, set_stages};
use crate::resume_helpers::ev;
use crate::setup_hold::{script_ends, subtask_at};
use crate::shells_come_back::{restart, shell};
use crate::subtasks::{finish, fixture, start};

/// One agent may work: the first task has it, the second one waits.
fn one_works_one_waits(f: &Fixture) -> (Task, Task) {
    f.settings.lock().unwrap().agents.max_running_agents = Some(1);
    (started(f, "First"), started(f, "Second"))
}

fn started(f: &Fixture, title: &str) -> Task {
    let task = f.created(json!({ "title": title, "agent": "claude-code" }));
    f.with_workspace(&task.id);
    start(f, &task.id);
    f.settle();
    f.task(&task.id)
}

/// The agent of the task ends its turn, so its slot is free.
fn turn_ends(f: &Fixture, id: &str) {
    let ended = json!({ "stage": "implement" });
    ev(f, id, "agent", "agent.finished", ended);
    f.settle();
}

fn block(f: &Fixture, id: &str) {
    ev(f, id, "human", "task.blocked", json!({}));
    assert_eq!(f.task(id).state, TaskState::Blocked);
}

/// The task is ready again, by `kind`, and its stage starts, as there is a free slot.
fn ready_again_starts(f: &Fixture, id: &str, kind: &str, payload: Value) {
    ev(f, id, "human", kind, payload);
    f.settle();
    let task = f.task(id);
    assert_eq!(task.state, TaskState::Running, "{kind}");
    assert!(task.slot_stages.is_empty(), "{kind}");
}

fn slot_waits(f: &Fixture, id: &str) -> Vec<Value> {
    let mut warnings = payloads_of(f, id, "workspace.warning");
    warnings.retain(|warning| warning["kind"] == "agent-slot");
    warnings
}

#[test]
fn a_stage_waits_for_a_free_slot_and_says_why() {
    let f = fixture();
    let (first, second) = one_works_one_waits(&f);

    assert_eq!(first.state, TaskState::Running);
    assert_eq!(second.state, TaskState::Ready);
    assert_eq!(f.ptys().len(), 1);
    let waits = slot_waits(&f, &second.id);
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert_eq!(
        waits[0]["message"],
        "The implement stage waits for a free agent slot (1 at work, agents.maxRunningAgents is \
         1). It starts by itself"
    );

    assert!(second.waits_for_slot());
    assert!(!first.waits_for_slot());

    // An agent that ended its turn leaves its slot, so a parent never blocks its subtasks.
    turn_ends(&f, &first.id);

    let second = f.task(&second.id);
    assert_eq!(second.state, TaskState::Running);
    assert!(second.slot_stages.is_empty());
    assert_eq!(f.ptys().len(), 2);
    assert_eq!(slot_waits(&f, &second.id).len(), 1);
}

/// Regression test: the slot came free while the task was blocked. After the unblock it said that
/// it waits for a slot for good, and nothing started it.
#[test]
fn a_blocked_task_that_waited_for_a_slot_starts_once_it_is_ready_again() {
    for (kind, payload) in [
        ("task.unblocked", json!({})),
        ("state.overridden", json!({ "to": "ready" })),
    ] {
        let f = fixture();
        let (first, second) = one_works_one_waits(&f);
        block(&f, &second.id);
        turn_ends(&f, &first.id);
        assert_eq!(f.task(&second.id).state, TaskState::Blocked);

        ready_again_starts(&f, &second.id, kind, payload);
        assert_eq!(f.ptys().len(), 2);
    }
}

#[test]
fn a_blocked_task_leaves_the_free_slot_to_the_next_one() {
    let f = fixture();
    let (first, second) = one_works_one_waits(&f);
    let third = started(&f, "Third");
    assert!(third.waits_for_slot());
    block(&f, &second.id);

    turn_ends(&f, &first.id);
    assert_eq!(f.task(&third.id).state, TaskState::Running);

    // No slot is free now: the task waits, and says so.
    ev(&f, &second.id, "human", "task.unblocked", json!({}));
    f.settle();
    assert!(f.task(&second.id).waits_for_slot());

    turn_ends(&f, &third.id);
    assert_eq!(f.task(&second.id).state, TaskState::Running);
}

#[test]
fn a_task_that_was_blocked_over_a_restart_starts_after_its_unblock() {
    let mut f = fixture();
    let (first, second) = one_works_one_waits(&f);
    block(&f, &second.id);
    f.runner.stop();
    finish(&f, &first.id);
    restart(&mut f, &second.id, &[]);
    f.runner.run.resume_agents();
    f.settle();
    assert_eq!(f.task(&second.id).state, TaskState::Blocked);

    ready_again_starts(&f, &second.id, "task.unblocked", json!({}));
}

#[test]
fn a_task_that_ended_and_is_opened_again_waits_and_says_so_again() {
    let f = fixture();
    let (_, second) = one_works_one_waits(&f);

    finish(&f, &second.id);
    assert!(f.task(&second.id).slot_stages.is_empty());
    let again = json!({ "to": "ready", "stage": "implement" });
    ev(&f, &second.id, "human", "state.overridden", again);

    assert!(f.task(&second.id).waits_for_slot());
    assert_eq!(slot_waits(&f, &second.id).len(), 2);
}

#[test]
fn a_start_by_hand_waits_for_a_slot_too() {
    let f = fixture();
    let (_, second) = one_works_one_waits(&f);

    let run = &f.runner.run;
    run.start_by_hand(&second.id, "claude-code", None, None)
        .unwrap();
    f.settle();

    assert!(f.runner.run.waits_for_slot(&second.id));
    assert_eq!(f.task(&second.id).state, TaskState::Ready);
    assert_eq!(f.ptys().len(), 1);
    assert_eq!(slot_waits(&f, &second.id).len(), 1);
}

/// Regression test: a stage that waited for a slot, ran and failed answered a new start with
/// "waits for a slot", although it went on at once.
#[test]
fn a_failed_stage_that_waited_for_a_slot_before_goes_on_at_once() {
    let f = fixture();
    let (first, second) = one_works_one_waits(&f);
    let run = &f.runner.run;
    run.start_by_hand(&second.id, "claude-code", None, None)
        .unwrap();
    assert!(run.waits_for_slot(&second.id));
    turn_ends(&f, &first.id);
    assert_eq!(f.task(&second.id).state, TaskState::Running);
    let failed = json!({ "stage": "implement", "sessionId": "s-1" });
    ev(&f, &second.id, "agent", "agent.failed", failed);
    assert_eq!(f.task(&second.id).state, TaskState::Failed);

    run.start_by_hand(&second.id, "claude-code", None, None)
        .unwrap();
    f.settle();

    assert!(!run.waits_for_slot(&second.id));
    assert_eq!(f.task(&second.id).state, TaskState::Running);
}

/// Regression test: the stage that a restart cut waits for the owner, so its slot looked free. The
/// waiting stage started, and the Resume then came on top.
#[test]
fn a_stage_that_a_restart_cut_keeps_its_slot_until_it_ends() {
    let mut f = fixture();
    let (first, second) = one_works_one_waits(&f);
    let list = [shell("1", Some("claude-code"), Some("s-1"))];

    restart(&mut f, &first.id, &list);
    f.runner.run.resume_agents();
    f.settle();

    assert_eq!(f.task(&first.id).state, TaskState::NeedsInput);
    assert!(f.task(&second.id).waits_for_slot());

    ev(&f, &first.id, "human", "agent.resumed", json!({}));
    assert_eq!(f.task(&first.id).state, TaskState::Running);
    assert!(f.task(&second.id).waits_for_slot());

    turn_ends(&f, &first.id);
    assert_eq!(f.task(&second.id).state, TaskState::Running);
}

/// The slot comes free while no daemon runs, then the daemon starts.
fn free_and_restart(f: &mut Fixture, works: &str, waits: &str) {
    f.runner.stop();
    finish(f, works);
    assert_eq!(f.task(waits).state, TaskState::Ready);
    restart(f, waits, &[]);
    f.runner.run.resume_agents();
    f.settle();
    assert_eq!(f.task(waits).state, TaskState::Running);
}

#[test]
fn a_stage_that_waited_for_a_slot_starts_after_a_restart() {
    let mut f = fixture();
    let (first, second) = one_works_one_waits(&f);

    free_and_restart(&mut f, &first.id, &second.id);
}

/// Regression test: the task's own agent started after a restart.
#[test]
fn a_restart_keeps_the_agent_that_was_picked_for_a_waiting_stage() {
    let mut f = fixture();
    let (first, second) = one_works_one_waits(&f);
    let run = &f.runner.run;
    run.start_by_hand(&second.id, "codex", None, None).unwrap();
    f.settle();

    free_and_restart(&mut f, &first.id, &second.id);

    let launched = payloads_of(&f, &second.id, "agent.launched");
    assert_eq!(launched.len(), 1, "{launched:?}");
    assert_eq!(launched[0]["agent"], "codex");
}

/// Implement has its own agent, Codex. One task has the only slot; a subtask asks about its failed
/// setup script, and a person picks `agent` for its Implement.
fn picked_with_no_slot(f: &Fixture, agent: &str) -> (Task, Task) {
    let implement = Stage {
        agent: Some("codex".into()),
        args: Some("--model gpt-5".into()),
        ..Stage::new("implement", StageKind::Agent, Gate::Manual)
    };
    set_stages(f, vec![implement]);
    f.settings.lock().unwrap().agents.max_running_agents = Some(1);
    let first = f.implementing("implement");
    assert_eq!(first.state, TaskState::Running);
    let child = subtask_at(f, "implement");
    f.runner.run.setup_starts(&child);
    f.with_workspace(&child.id);
    script_ends(f, &child.id, 7);
    assert_eq!(f.task(&child.id).state, TaskState::NeedsInput);
    let pick = Pick {
        agent: Some(agent),
        stage: Some("implement"),
    };
    by_hand(f, &child.id, pick);
    (first, child)
}

fn by_hand(f: &Fixture, id: &str, pick: Pick<'_>) {
    let run = &f.runner.run;
    run.start_by_hand(id, pick, None, None).unwrap();
    f.settle();
    assert_eq!(f.task(id).state, TaskState::Ready);
    assert!(run.waits_for_slot(id));
}

/// The slot comes free: `agent` starts on Implement, as the pick for it, with no words of Codex.
fn starts_the_pick(f: &Fixture, first: &str, child: &str, agent: &str) {
    turn_ends(f, first);

    assert_eq!(f.task(child).state, TaskState::Running);
    let launched = payloads_of(f, child, "agent.launched");
    assert_eq!(launched.len(), 1, "{launched:?}");
    assert_eq!(launched[0]["agent"], agent);
    assert_eq!(launched[0]["stage"], "implement");
    assert_eq!(last_start(f, child, "implement")["picked"], agent);
    let script = f.launch_script(child, launched[0]["terminal"].as_str().unwrap());
    assert!(!script.contains("gpt-5"), "{script}");
    assert_eq!(f.task(child).agent.as_deref(), Some("claude-code"));
}

/// Regression test: Codex started. The second pick is the task's own agent.
#[test]
fn a_pick_for_a_stage_with_its_own_agent_outlives_the_wait_for_a_slot() {
    for agent in ["gemini", "claude-code"] {
        let f = fixture();
        let (first, child) = picked_with_no_slot(&f, agent);
        // A start that names no agent changes nothing.
        by_hand(&f, &child.id, Pick::default());

        let waits = slot_waits(&f, &child.id);
        assert_eq!(waits.len(), 1, "{waits:?}");
        assert_eq!(waits[0]["agent"], agent);
        assert_eq!(waits[0]["picked"], true);
        starts_the_pick(&f, &first.id, &child.id, agent);
    }
}

#[test]
fn a_newer_pick_takes_the_place_of_the_one_that_waits_for_a_slot() {
    let f = fixture();
    let (first, child) = picked_with_no_slot(&f, "gemini");

    by_hand(&f, &child.id, "claude-code".into());

    assert_eq!(slot_waits(&f, &child.id).len(), 2);
    starts_the_pick(&f, &first.id, &child.id, "claude-code");
}

/// Regression test: the agent started again without what to change.
#[test]
fn a_restart_keeps_the_reason_of_a_send_back_that_waits() {
    let mut f = fixture();
    let first = f.created(json!({ "title": "First", "agent": "claude-code" }));
    f.with_workspace(&first.id);
    start(&f, &first.id);
    f.settle();
    let second = f.created(json!({ "title": "Second", "agent": "claude-code" }));
    let review = json!({ "to": "review", "stage": "review" });
    ev(&f, &second.id, "human", "state.overridden", review);
    f.with_workspace(&second.id);
    f.settings.lock().unwrap().agents.max_running_agents = Some(1);
    let reason = json!({ "reason": "Fix the dates" });
    ev(&f, &second.id, "human", "review.changes-requested", reason);
    assert_eq!(slot_waits(&f, &second.id).len(), 1);

    free_and_restart(&mut f, &first.id, &second.id);

    let script = f.launch_script(&second.id, "1");
    assert!(script.contains("What to change: Fix the dates"), "{script}");
}

/// Regression test: agents that read the context were not counted and never waited.
#[test]
fn a_context_stage_with_an_agent_takes_a_slot_too() {
    let mut f = fixture();
    let context = Stage::new("context", StageKind::Context, Gate::Manual);
    set_stages(&f, vec![context]);
    make_skill(&f.home, "jira-ticket");
    f.settings.lock().unwrap().agents.max_running_agents = Some(1);
    let made = |title: &str| {
        let task = f.created(json!({
            "title": title, "agent": "claude-code",
            "context": { "source": "skill", "skill": "jira-ticket", "ref": "ABC-1" },
        }));
        f.with_workspace(&task.id)
    };
    let (first, second) = (made("First"), made("Second"));

    assert_eq!(first.state, TaskState::Running);
    assert_eq!(second.state, TaskState::Ready);
    assert_eq!(slot_waits(&f, &second.id).len(), 1);

    free_and_restart(&mut f, &first.id, &second.id);
}

#[test]
fn no_limit_starts_every_agent() {
    let f = fixture();
    for title in ["First", "Second", "Third"] {
        let task = f.created(json!({ "title": title, "agent": "claude-code" }));
        f.with_workspace(&task.id);
        start(&f, &task.id);
        f.settle();
        assert_eq!(f.task(&task.id).state, TaskState::Running);
        assert!(slot_waits(&f, &task.id).is_empty());
    }
}
