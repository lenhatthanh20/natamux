//! T-0511 (design-delegation 3.7): a stage shell that an open subtask was made from stays open
//! while that subtask lives, and closes when the last one ends and its stage is over.

use natamux_daemon::terminals::open_shells::OpenShells;
use natamux_daemon::terminals::shell_files::OpenShell;
use natamux_proto::stages::schema::{Gate, Stage, StageGroup, StageKind, Step};
use natamux_proto::tasks::task::Task;
use serde_json::json;

use crate::context::{report, set_stages};
use crate::shells_come_back::{paused_shell, restart, shell};
use crate::{Fixture, wait_for};

/// Implement (Shell 1), Write docs (Shell 7, own agent, ends its shell), Finish, Release.
pub fn docs_pipeline(f: &Fixture, args: Option<&str>, end_shell: bool) {
    let docs = Stage {
        agent: Some("codex".into()),
        args: args.map(String::from),
        end_shell: end_shell.then_some(true),
        ..Stage::new("write-docs", StageKind::Agent, Gate::Auto)
    };
    set_stages(
        f,
        vec![
            Stage::new("implement", StageKind::Agent, Gate::Auto),
            docs,
            Stage::new("finish", StageKind::Agent, Gate::Auto),
            Stage::new("release", StageKind::Release, Gate::Manual),
        ],
    );
}

/// Write docs runs in Shell 7.
fn writing_docs(f: &Fixture) -> Task {
    docs_pipeline(f, None, true);
    let task = f.implementing("implement");
    report(f, &task.id, "1");
    f.settle();
    assert_eq!(f.task(&task.id).stage, "write-docs");
    task
}

/// A subtask made by the parent's agent; `terminal` is the one it ran in.
fn subtask(f: &Fixture, parent: &str, terminal: Option<&str>) -> Task {
    let mut input = json!({ "title": "Part A", "parentId": parent });
    if let Some(terminal) = terminal {
        input["terminal"] = json!(terminal);
    }
    let child = f.tasks.create_task(Some(&input), &[], true).unwrap();
    f.bus.deliver_all();
    f.settle();
    child
}

/// The agent of Write docs runs `natamux done` and ends its turn.
fn done_and_turn_end(f: &Fixture, id: &str) {
    report(f, id, "7");
    f.settle();
    assert!(f.runner.run.take_report(id, "7"));
    f.settle();
}

fn finish(f: &Fixture, id: &str) {
    f.apply(
        id,
        json!({ "source": "human", "type": "state.overridden", "payload": { "to": "done" } }),
    );
}

fn terminals(f: &Fixture, id: &str) -> Vec<String> {
    f.terminals.list(id)
}

fn closed(f: &Fixture, id: &str) {
    wait_for(|| f.pty(1).killed());
    wait_for(|| terminals(f, id) == ["1"]);
}

/// Regression test: the shell with the parent's agent closed while its subtask ran, so the
/// notices of the subtask had no agent to reach.
#[test]
fn keeps_the_shell_of_a_stage_while_a_subtask_made_from_it_is_open() {
    let f = Fixture::new();
    let task = writing_docs(&f);
    subtask(&f, &task.id, Some("7"));

    done_and_turn_end(&f, &task.id);

    assert!(!f.pty(1).killed());
    assert_eq!(terminals(&f, &task.id), ["1", "7"]);
}

#[test]
fn closes_the_kept_shell_when_its_last_subtask_is_done() {
    let f = Fixture::new();
    let task = writing_docs(&f);
    let child = subtask(&f, &task.id, Some("7"));
    done_and_turn_end(&f, &task.id);

    finish(&f, &child.id);

    closed(&f, &task.id);
    assert!(!f.pty(0).killed());
}

#[test]
fn closes_the_kept_shell_when_its_last_subtask_is_cancelled() {
    let f = Fixture::new();
    let task = writing_docs(&f);
    let child = subtask(&f, &task.id, Some("7"));
    done_and_turn_end(&f, &task.id);

    f.apply(
        &child.id,
        json!({ "source": "human", "type": "task.cancelled" }),
    );

    closed(&f, &task.id);
}

/// A delete event carries no parent id, so the close runs from `start_waiting`.
#[test]
fn closes_the_kept_shell_when_its_last_subtask_is_deleted() {
    let f = Fixture::new();
    let task = writing_docs(&f);
    let child = subtask(&f, &task.id, Some("7"));
    done_and_turn_end(&f, &task.id);

    f.tasks.delete_task(&child.id).unwrap();
    f.bus.deliver_all();
    f.settle();

    closed(&f, &task.id);
}

#[test]
fn keeps_the_shell_until_the_last_of_two_subtasks_ends() {
    let f = Fixture::new();
    let task = writing_docs(&f);
    let first = subtask(&f, &task.id, Some("7"));
    let second = subtask(&f, &task.id, Some("7"));
    done_and_turn_end(&f, &task.id);

    finish(&f, &first.id);
    assert!(!f.pty(1).killed());
    assert_eq!(terminals(&f, &task.id), ["1", "7"]);

    finish(&f, &second.id);
    closed(&f, &task.id);
}

#[test]
fn keeps_the_shell_when_the_last_subtask_ends_while_its_stage_still_works() {
    let f = Fixture::new();
    let task = writing_docs(&f);
    let child = subtask(&f, &task.id, Some("7"));

    finish(&f, &child.id);
    f.runner.run.close_kept_shells(&task.id);
    f.settle();

    assert_eq!(f.task(&task.id).stage, "write-docs");
    assert!(!f.pty(1).killed());
    assert_eq!(terminals(&f, &task.id), ["1", "7"]);
}

#[test]
fn closes_a_shell_as_before_when_no_open_subtask_names_it() {
    let f = Fixture::new();
    let task = writing_docs(&f);
    subtask(&f, &task.id, None);
    subtask(&f, &task.id, Some("1"));

    done_and_turn_end(&f, &task.id);

    closed(&f, &task.id);
}

/// Build = parallel [implement (Shell 1), write-docs (own agent, ends its shell)], then Finish.
/// Write docs is done with a subtask made from its shell while Implement still works.
fn group_lane_done(f: &Fixture) -> (Task, Task, String) {
    let docs = Stage {
        agent: Some("codex".into()),
        end_shell: Some(true),
        ..Stage::new("write-docs", StageKind::Agent, Gate::Auto)
    };
    f.settings.lock().unwrap().stages = vec![
        Step::Group(StageGroup {
            id: "build".into(),
            name: None,
            parallel: vec![Stage::new("implement", StageKind::Agent, Gate::Auto), docs],
        }),
        Step::Stage(Stage::new("finish", StageKind::Agent, Gate::Auto)),
        Step::Stage(Stage::new("release", StageKind::Release, Gate::Manual)),
    ];
    let task = f.implementing("build");
    let docs_terminal = terminals(f, &task.id)
        .into_iter()
        .find(|name| name != "1")
        .unwrap();
    let child = subtask(f, &task.id, Some(&docs_terminal));
    report(f, &task.id, &docs_terminal);
    f.settle();
    f.runner.run.take_report(&task.id, &docs_terminal);
    f.settle();
    assert_eq!(f.task(&task.id).stage, "build");
    let lanes = f.task(&task.id).lanes;
    assert_eq!(lanes.get("write-docs"), Some(&json!("done")));
    assert_eq!(terminals(f, &task.id), ["1", docs_terminal.as_str()]);
    (task, child, docs_terminal)
}

/// Implement passes later: the next stage starts and the docs shell stays closed.
fn closed_in_group(f: &Fixture, id: &str, docs_terminal: &str) {
    closed(f, id);
    report(f, id, "1");
    f.settle();
    assert_eq!(f.task(id).stage, "finish");
    assert!(!terminals(f, id).contains(&docs_terminal.to_string()));
}

/// Regression test: the parent was not in `waiting_for_tasks` (its group still worked), so the
/// kept shell stayed open until the task finished.
#[test]
fn closes_the_kept_shell_of_a_group_lane_when_its_subtask_is_done() {
    let f = Fixture::new();
    let (task, child, docs) = group_lane_done(&f);

    finish(&f, &child.id);

    closed_in_group(&f, &task.id, &docs);
}

#[test]
fn closes_the_kept_shell_of_a_group_lane_when_its_subtask_is_cancelled() {
    let f = Fixture::new();
    let (task, child, docs) = group_lane_done(&f);

    f.apply(
        &child.id,
        json!({ "source": "human", "type": "task.cancelled" }),
    );

    closed_in_group(&f, &task.id, &docs);
}

#[test]
fn closes_the_kept_shell_of_a_group_lane_when_its_subtask_is_deleted() {
    let f = Fixture::new();
    let (task, child, docs) = group_lane_done(&f);

    f.tasks.delete_task(&child.id).unwrap();
    f.bus.deliver_all();
    f.settle();

    closed_in_group(&f, &task.id, &docs);
}

/// The daemon restarts while Write docs' shell is kept for its subtask, then `end` ends that
/// subtask while Implement still works.
fn group_lane_after_restart(end: impl Fn(&Fixture, &str)) {
    let mut f = Fixture::new();
    let (task, child, docs) = group_lane_done(&f);
    let list = [
        shell("1", Some("claude-code"), Some("s-1")),
        shell(&docs, Some("codex"), Some("x-8")),
    ];
    let open = restart(&mut f, &task.id, &list);
    assert!(open.waiting(&task.id).contains(&docs));

    end(&f, &child.id);

    assert_gone(&open, &task.id, &docs);
    assert!(!terminals(&f, &task.id).contains(&docs));
    report(&f, &task.id, "1");
    f.settle();
    assert_eq!(f.task(&task.id).stage, "finish");
    assert_gone(&open, &task.id, &docs);
    assert!(!terminals(&f, &task.id).contains(&docs));
}

/// Regression test: the parent's kept shell was known only in memory, so after a restart the
/// agent of a stage that was over came back.
#[test]
fn drops_the_kept_shell_of_a_group_lane_after_a_restart_when_its_subtask_is_done() {
    group_lane_after_restart(|f, id| finish(f, id));
}

#[test]
fn drops_the_kept_shell_of_a_group_lane_after_a_restart_when_its_subtask_is_cancelled() {
    group_lane_after_restart(|f, id| {
        f.apply(
            id,
            json!({ "source": "human", "type": "task.cancelled" }),
        );
    });
}

#[test]
fn drops_the_kept_shell_of_a_group_lane_after_a_restart_when_its_subtask_is_deleted() {
    group_lane_after_restart(|f, id| {
        f.tasks.delete_task(id).unwrap();
        f.bus.deliver_all();
        f.settle();
    });
}

fn assert_gone(open: &OpenShells, id: &str, terminal: &str) {
    assert!(!open.was_running(id, terminal));
    assert_eq!(open.session_of(id, terminal, "codex"), None);
    assert!(!open.is_paused(id, terminal));
    assert!(!open.waiting(id).contains(&terminal.to_string()));
    assert!(open.restoring(id).iter().all(|(name, _)| name != terminal));
}

/// The kept shell is not open when its last subtask ends: only the list of open shells knows it.
fn dropped_after_restart(shell_7: OpenShell) {
    let mut f = Fixture::new();
    let task = writing_docs(&f);
    let child = subtask(&f, &task.id, Some("7"));
    done_and_turn_end(&f, &task.id);
    let list = [shell_7, shell("6", Some("copilot"), Some("c-6"))];
    let open = restart(&mut f, &task.id, &list);
    assert!(open.waiting(&task.id).contains(&"7".to_string()));

    finish(&f, &child.id);
    // The new runner has not met the waiting parent (the daemon's resume does): ask it directly.
    f.runner.run.close_kept_shells(&task.id);
    f.settle();

    assert_gone(&open, &task.id, "7");
    assert!(open.was_running(&task.id, "6"));
    assert_eq!(
        open.session_of(&task.id, "6", "copilot").as_deref(),
        Some("c-6")
    );
    assert_eq!(open.waiting(&task.id), ["6"]);
}

/// Regression test: opening the pane brought back the agent of a stage that was over.
#[test]
fn drops_a_kept_shell_that_waits_after_a_restart_from_the_open_shells() {
    dropped_after_restart(shell("7", Some("codex"), Some("x-7")));
}

/// Regression test: a paused kept shell was left in the open shells too.
#[test]
fn drops_a_paused_kept_shell_from_the_open_shells() {
    dropped_after_restart(paused_shell("7", "codex", "x-7"));
}

/// Regression test: the shell waited for the turn end, the agent then made a subtask in the same
/// turn, and the timer closed it.
#[test]
fn keeps_a_shell_that_waits_for_the_turn_end_when_a_subtask_now_names_it() {
    let mut f = Fixture::new();
    f.with_end_shell_grace(150);
    let task = writing_docs(&f);

    report(&f, &task.id, "7");
    f.settle();
    assert_eq!(f.runner.run.closing_shells(&task.id), ["7"]);
    subtask(&f, &task.id, Some("7"));
    wait_for(|| f.runner.run.closing_shells(&task.id).is_empty());
    // The timer takes the entry first and decides after it.
    std::thread::sleep(std::time::Duration::from_millis(100));
    f.settle();

    assert!(!f.pty(1).killed());
    assert_eq!(terminals(&f, &task.id), ["1", "7"]);
}
