//! A stage that a plan limit stopped resumes after the limit resets, when a person planned it.

use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::stages::launcher::GO_ON_PROMPT;
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Value, json};

use crate::context::payloads_of;
use crate::resume_helpers::{ev, resume, script_has};
use crate::shells_come_back::{restart, shell};
use crate::{FakePty, Fixture};

const MINUTE: i64 = 60_000;
/// The clock of the fixture starts at 09:00.
const RESET: &str = "2026-10-09T11:00:00.000Z";
const TO_RESET: i64 = 120 * MINUTE;
/// The first check that finds a plan due.
const TO_RESUME: i64 = TO_RESET + 2 * MINUTE;

/// Claude Code works on the spec in Terminal 1.
fn at_work(f: &Fixture) -> (Task, FakePty) {
    let made = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    let task = f.with_workspace(&made.id);
    let pty = f.ptys().pop().unwrap();
    pty.set_program(Some("node"));
    (task, pty)
}

fn fail(f: &Fixture, id: &str, resets_at: Option<&str>) {
    let mut payload = json!({ "stage": "spec", "sessionId": "s-1" });
    if let Some(at) = resets_at {
        payload["resetsAt"] = json!(at);
    }
    ev(f, id, "agent", "agent.failed", payload);
    assert_eq!(f.task(id).state, TaskState::Failed);
}

/// The agent stopped at its plan limit and still runs, at the menu it shows then.
fn at_limit(f: &Fixture) -> (Task, FakePty) {
    let (task, pty) = at_work(f);
    fail(f, &task.id, Some(RESET));
    (task, pty)
}

/// A click on the button, or on its Cancel. False when it is refused.
fn plan(f: &Fixture, id: &str, on: bool) -> bool {
    let set = f.runner.run.set_resume_plan(id, "spec", on);
    f.settle();
    set.is_ok()
}

/// One check of the plans. True when the stage of the task runs after it.
fn check(f: &Fixture, id: &str) -> bool {
    f.runner.run.resume_planned();
    f.settle();
    f.task(id).state == TaskState::Running
}

fn clicks(f: &Fixture, id: &str) -> Vec<Value> {
    payloads_of(f, id, "stage.resume-set")
}

#[test]
fn one_click_resumes_the_stage_once_after_the_reset() {
    let f = Fixture::new();
    let (task, old) = at_limit(&f);
    assert!(plan(&f, &task.id, true));
    // A double click.
    assert!(plan(&f, &task.id, true));
    let on = json!({ "stage": "spec", "on": true });
    assert_eq!(clicks(&f, &task.id), [on]);
    let click = f.last_of(&task.id, "stage.resume-set").unwrap();
    assert_eq!(click.source, "human");

    f.advance(TO_RESET);
    assert!(!check(&f, &task.id));
    f.advance(TO_RESUME - TO_RESET);
    assert!(check(&f, &task.id));

    // Nothing was typed into the menu of the old agent.
    assert!(old.killed());
    assert!(!old.written().concat().contains(GO_ON_PROMPT));
    assert!(script_has(&f, &task.id, "1", "--resume 's-1'"));
    assert!(script_has(&f, &task.id, "1", GO_ON_PROMPT));
    let resumed = f.last_of(&task.id, "agent.resumed").unwrap();
    assert_eq!(resumed.source, "system");

    // The next limit asks for a click of its own.
    fail(&f, &task.id, Some("2026-10-09T16:00:00.000Z"));
    f.advance(24 * 60 * MINUTE);
    assert!(!check(&f, &task.id));
}

#[test]
fn nothing_resumes_without_a_click_or_after_a_cancel() {
    let f = Fixture::new();
    let (task, _) = at_limit(&f);
    let (cancelled, _) = at_limit(&f);
    assert!(plan(&f, &cancelled.id, true));
    assert!(plan(&f, &cancelled.id, false));
    f.advance(TO_RESUME);
    assert!(!check(&f, &task.id));
    assert!(!check(&f, &cancelled.id));
    assert!(clicks(&f, &task.id).is_empty());
}

#[test]
fn a_resume_by_hand_ends_the_plan() {
    let f = Fixture::new();
    let (task, _) = at_limit(&f);
    assert!(plan(&f, &task.id, true));
    resume(&f, &task.id, json!({ "stage": "spec" }));
    fail(&f, &task.id, None);
    f.advance(TO_RESUME);
    assert!(!check(&f, &task.id));
}

#[test]
fn refuses_a_plan_without_a_reset_time_ahead() {
    let f = Fixture::new();
    let (running, _) = at_work(&f);
    assert!(!plan(&f, &running.id, true));
    fail(&f, &running.id, None);
    assert!(!plan(&f, &running.id, true));

    let (task, _) = at_limit(&f);
    f.advance(TO_RESET);
    assert!(!plan(&f, &task.id, true));
    assert!(clicks(&f, &task.id).is_empty());
}

#[test]
fn a_plan_outlasts_a_restart_of_the_daemon() {
    let mut f = Fixture::on(Scheduler::manual());
    let (task, _) = at_limit(&f);
    assert!(plan(&f, &task.id, true));

    let open = [shell("1", Some("claude-code"), Some("s-1"))];
    restart(&mut f, &task.id, &open);
    f.runner.run.after_daemon_start();
    f.settle();
    let minute = || {
        f.terminals.scheduler().advance(MINUTE as u64);
        f.settle();
        f.task(&task.id).state
    };
    assert_eq!(minute(), TaskState::Failed);
    f.advance(TO_RESUME);
    assert_eq!(minute(), TaskState::Running);
    assert!(script_has(&f, &task.id, "1", "--resume 's-1'"));
    assert!(script_has(&f, &task.id, "1", GO_ON_PROMPT));
}

#[test]
fn planned_stages_resume_one_by_one_and_only_into_a_free_slot() {
    let f = Fixture::new();
    let (first, _) = at_limit(&f);
    let (second, _) = at_limit(&f);
    let (busy, _) = at_work(&f);
    assert!(plan(&f, &first.id, true));
    assert!(plan(&f, &second.id, true));
    f.advance(TO_RESUME);

    f.settings.lock().unwrap().agents.max_running_agents = Some(1);
    assert!(!check(&f, &first.id));
    let ended = json!({ "stage": "spec" });
    ev(&f, &busy.id, "agent", "agent.finished", ended);
    f.settings.lock().unwrap().agents.max_running_agents = None;
    assert!(check(&f, &first.id));
    assert_eq!(f.task(&second.id).state, TaskState::Failed);
    assert!(check(&f, &second.id));
}

#[test]
fn an_unsent_text_holds_the_plan_for_ten_minutes() {
    let f = Fixture::on(Scheduler::manual());
    let (task, _) = at_limit(&f);
    assert!(plan(&f, &task.id, true));
    f.advance(TO_RESUME);
    f.terminals.input(&task.id, "1", None, "wait");
    assert!(!check(&f, &task.id));
    f.terminals.scheduler().advance(10 * MINUTE as u64);
    assert!(check(&f, &task.id));
}

#[test]
fn an_unsent_command_in_the_shell_of_a_gone_agent_never_runs() {
    let f = Fixture::on(Scheduler::manual());
    let (task, old) = at_limit(&f);
    assert!(plan(&f, &task.id, true));
    f.advance(TO_RESUME);
    old.set_program(Some("zsh"));
    f.terminals.input(&task.id, "1", None, "git push");
    f.terminals.scheduler().advance(10 * MINUTE as u64);
    let typed = old.written();

    assert!(check(&f, &task.id));
    assert!(old.killed());
    assert_eq!(old.written(), typed);
    assert!(script_has(&f, &task.id, "1", "--resume 's-1'"));
}

#[test]
fn a_program_that_is_no_agent_holds_the_plan_until_it_ends() {
    let f = Fixture::new();
    let (task, pty) = at_limit(&f);
    assert!(plan(&f, &task.id, true));
    pty.set_program(Some("vim"));
    pty.state().command_lines = Some(vec!["vim notes.md".into()]);
    f.advance(TO_RESUME);
    let typed = pty.written();

    assert!(!check(&f, &task.id));
    assert!(!pty.killed());
    assert_eq!(pty.written(), typed);

    pty.set_program(Some("zsh"));
    pty.state().command_lines = Some(Vec::new());
    assert!(check(&f, &task.id));
    assert!(script_has(&f, &task.id, "1", "--resume 's-1'"));
}

#[test]
fn a_removal_of_the_workspace_that_is_refused_keeps_the_plan() {
    let f = Fixture::new();
    let (task, _) = at_limit(&f);
    assert!(plan(&f, &task.id, true));
    f.advance(TO_RESUME);
    let run = &f.runner.run;

    run.hold_starts(&task.id, true);
    f.terminals.close(&task.id);
    assert!(!check(&f, &task.id));

    run.hold_starts(&task.id, false);
    f.settle();
    assert!(check(&f, &task.id));
}
