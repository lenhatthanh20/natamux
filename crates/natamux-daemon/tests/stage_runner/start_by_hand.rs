//! An agent started by a person, or by `task create --start`: one agent per stage, in the
//! terminal of the stage and with its prompt (T-0515 M128, M129, M145, M148, M152, M241).

use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::stages::shells::LAUNCH_GRACE_MS;
use natamux_proto::stages::schema::{Gate, Stage, StageKind};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::StageAction;
use natamux_stages::checks::Ran;
use serde_json::{Value, json};

use crate::context::{act_to, payloads_of, set_stages};
use crate::resume_helpers::ev;
use crate::{FakePty, Fixture, expect_submitted};

/// Implement has words of its own, so its agent runs in Terminal 6, not in Terminal 1.
fn in_own_shell(f: &Fixture) -> Task {
    let implement = Stage {
        args: Some("--model gpt-5".into()),
        ..Stage::new("implement", StageKind::Agent, Gate::Auto)
    };
    set_stages(f, vec![implement]);
    let made = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    f.with_workspace(&made.id);
    f.runner
        .run
        .start_by_hand(&made.id, "claude-code", None, None)
        .unwrap();
    f.settle();
    f.task(&made.id)
}

fn start(f: &Fixture, id: &str, agent: &str, prompt: Option<&str>) -> Task {
    let run = &f.runner.run;
    run.start_by_hand(id, agent, prompt, None).unwrap();
    f.settle();
    f.task(id)
}

fn launches(f: &Fixture, id: &str) -> Vec<Value> {
    payloads_of(f, id, "agent.launched")
}

/// Terminal 1 shows that its agent did not start, and the shell is in front again.
fn fail_launch(f: &Fixture, id: &str, pty: &FakePty) {
    pty.set_program(Some("zsh"));
    f.apply(
        id,
        json!({ "source": "system", "type": "agent.failed", "payload": {
            "reason": "The agent did not start", "terminal": "1",
        } }),
    );
    assert_eq!(f.task(id).state, TaskState::Failed);
}

#[test]
fn starts_no_second_agent_beside_a_stage_in_a_shell_of_its_own() {
    let f = Fixture::new();
    let task = in_own_shell(&f);

    assert_eq!(task.state, TaskState::Running);
    assert_eq!(launches(&f, &task.id).len(), 1);
    assert_eq!(f.terminals.list(&task.id), ["6"]);

    start(&f, &task.id, "claude-code", None);
    assert_eq!(launches(&f, &task.id).len(), 1);
    assert_eq!(f.terminals.list(&task.id), ["6"]);
}

#[test]
fn gives_a_prompt_to_the_agent_of_a_stage_in_a_shell_of_its_own() {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = in_own_shell(&f);
    let pty = f.pty(0);
    pty.set_program(Some("node"));
    let ended = json!({ "stage": "implement" });
    ev(&f, &task.id, "agent", "agent.finished", ended);
    // The agent is up.
    scheduler.advance(10_000);

    start(&f, &task.id, "claude-code", Some("Also add a test"));
    // The Enter follows the paste.
    scheduler.advance(1_000);

    assert_eq!(f.terminals.list(&task.id), ["6"]);
    expect_submitted(&pty, "Also add a test");
}

#[test]
fn starts_the_agent_at_once_after_a_launch_that_failed() {
    let f = Fixture::new();
    let made = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    let task = f.with_workspace(&made.id);
    let first = f.launch_script(&task.id, "1");
    fail_launch(&f, &task.id, &f.pty(0));

    let after = start(&f, &task.id, "claude-code", None);

    assert_eq!(
        (after.stage.as_str(), after.state),
        ("spec", TaskState::Running)
    );
    assert_eq!(after.workspace, task.workspace);
    assert_eq!(launches(&f, &task.id).len(), 2);
    assert_eq!(f.launch_script(&task.id, "1"), first);
}

// The context of the task's own text ends inside the start, so the next stage starts on a thread
// of its own. The start did not wait for it and launched the shell a second time (HTTP 500).
#[test]
fn starts_one_agent_when_the_context_ends_inside_the_start() {
    let f = Fixture::new();
    // With the runner off, the context of the new task is not read yet.
    f.runner.stop();
    let made = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    f.with_workspace(&made.id);
    f.runner.start();

    let after = start(&f, &made.id, "codex", None);

    assert_eq!(
        (after.stage.as_str(), after.state),
        ("spec", TaskState::Running)
    );
    assert_eq!(launches(&f, &made.id).len(), 1);
    let script = f.launch_script(&made.id, "1");
    assert!(script.starts_with("codex "), "{script}");
    assert!(script.contains("Task: Export tasks"), "{script}");
}

#[test]
fn gives_a_running_stage_whose_agent_is_gone_its_prompt_again_not_the_title() {
    let f = Fixture::new();
    let made = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    let task = f.with_workspace(&made.id);
    let first = f.launch_script(&task.id, "1");
    f.pty(0).set_program(Some("zsh"));
    f.advance(LAUNCH_GRACE_MS + 1);

    start(&f, &task.id, "claude-code", None);

    assert_eq!(launches(&f, &task.id).len(), 2);
    assert_eq!(f.launch_script(&task.id, "1"), first);
}

#[test]
fn starts_the_picked_agent_for_a_running_stage_whose_agent_is_gone() {
    let f = Fixture::new();
    let made = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    let task = f.with_workspace(&made.id);
    f.pty(0).set_program(Some("zsh"));
    f.advance(LAUNCH_GRACE_MS + 1);

    let after = start(&f, &task.id, "codex", None);

    assert_eq!(after.agent.as_deref(), Some("codex"));
    assert!(f.launch_script(&task.id, "1").starts_with("codex "));
}

// T-0515 review 5: the picked agent got the session id of the agent that ran before it.
#[test]
fn starts_the_picked_agent_with_the_stage_prompt_not_the_session_of_the_agent_before() {
    for (first, picked) in [("claude-code", "codex"), ("codex", "claude-code")] {
        let f = Fixture::new();
        let made = f.created(json!({ "title": "Export tasks", "agent": first }));
        let task = f.with_workspace(&made.id);
        f.apply(
            &task.id,
            json!({ "source": "agent", "type": "agent.finished", "payload": {
                "stage": "spec", "sessionId": "s-1",
            } }),
        );
        assert_eq!(f.task(&task.id).state, TaskState::Idle);
        f.pty(0).set_program(Some("zsh"));
        f.advance(LAUNCH_GRACE_MS + 1);

        let after = start(&f, &task.id, picked, None);

        let script = f.launch_script(&task.id, "1");
        assert_eq!(script.starts_with("codex "), picked == "codex", "{script}");
        assert!(script.contains("Task: Export tasks"), "{picked}: {script}");
        assert!(!script.contains("'s-1'"), "{picked}: {script}");
        assert_eq!(
            (after.stage.as_str(), after.state),
            ("spec", TaskState::Running),
            "{picked}"
        );
        // The same agent started again goes on with its own session.
        f.apply(
            &task.id,
            json!({ "source": "agent", "type": "agent.finished", "payload": {
                "stage": "spec", "sessionId": "s-2",
            } }),
        );
        f.ptys().last().unwrap().set_program(Some("zsh"));
        f.advance(LAUNCH_GRACE_MS + 1);
        start(&f, &task.id, picked, None);
        let script = f.launch_script(&task.id, "1");
        assert!(script.contains("'s-2'"), "{picked}: {script}");
    }
}

#[test]
fn restart_after_a_retry_gives_the_stage_prompt_to_the_agent_that_still_runs() {
    let f = Fixture::new();
    let made = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    let task = f.with_workspace(&made.id);
    let pty = f.pty(0);
    pty.set_program(Some("node"));
    act_to(&f, &task.id, StageAction::Fail, None, Some("Wrong plan"));
    f.apply(
        &task.id,
        json!({ "source": "human", "type": "task.retried" }),
    );
    assert_eq!(f.task(&task.id).state, TaskState::Ready);

    let after = start(&f, &task.id, "claude-code", None);

    assert_eq!(after.state, TaskState::Running);
    assert_eq!(launches(&f, &task.id).len(), 1);
    expect_submitted(&pty, "Task: Export tasks");
}

#[test]
fn starts_no_agent_when_the_first_branch_has_no_path_to_take() {
    let f = Fixture::new();
    f.set_stages(json!([
        { "id": "plan", "kind": "agent", "gate": "auto" },
        // A branch has 2 to 4 paths. Both have a condition, so none is the Otherwise path.
        { "id": "route", "paths": [
            {
                "id": "yes",
                "when": { "type": "command", "run": "test -f .yes" },
                "stages": [{ "id": "inner", "kind": "agent", "gate": "auto" }],
            },
            {
                "id": "maybe",
                "when": { "type": "command", "run": "test -f .maybe" },
                "stages": [{ "id": "notes", "kind": "agent", "gate": "auto" }],
            },
        ] },
    ]));
    f.set_run_command(|_, _| Ran {
        code: 1,
        output: String::new(),
    });
    let made = f.created(json!({ "title": "Export", "stages": ["route"] }));
    f.with_workspace(&made.id);

    let after = start(&f, &made.id, "claude-code", None);

    assert_eq!(after.state, TaskState::Done);
    assert!(f.ptys().is_empty());
}
