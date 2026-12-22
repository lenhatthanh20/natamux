//! `agents.maxRunningAgents`: a new stage waits while that many agents work.

use natamux_proto::stages::schema::{Gate, Stage, StageKind};
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Value, json};

use crate::Fixture;
use crate::context::{make_skill, payloads_of, set_stages};
use crate::resume_helpers::ev;
use crate::shells_come_back::restart;
use crate::subtasks::{finish, fixture, start};

/// One agent may work: the first task has it, the second one waits.
fn one_works_one_waits(f: &Fixture) -> (Task, Task) {
    f.settings.lock().unwrap().agents.max_running_agents = Some(1);
    let made = |title: &str| {
        let task = f.created(json!({ "title": title, "agent": "claude-code" }));
        f.with_workspace(&task.id);
        start(f, &task.id);
        f.settle();
        f.task(&task.id)
    };
    (made("First"), made("Second"))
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

    // An agent that ended its turn leaves its slot, so a parent never blocks its subtasks.
    let ended = json!({ "stage": "implement" });
    ev(&f, &first.id, "agent", "agent.finished", ended);
    f.settle();

    assert_eq!(f.task(&second.id).state, TaskState::Running);
    assert_eq!(f.ptys().len(), 2);
    assert_eq!(slot_waits(&f, &second.id).len(), 1);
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
    let ended = json!({ "stage": "implement" });
    ev(&f, &first.id, "agent", "agent.finished", ended);
    f.settle();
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
