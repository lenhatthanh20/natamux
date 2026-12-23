//! The setup script of a new worktree goes before the agent of a subtask (T-0515 M49).

use natamux_daemon::stages::picked_agent::Pick;
use natamux_proto::stages::schema::{Gate, Stage, StageGroup, StageKind, Step};
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Value, json};

use crate::Fixture;
use crate::context::{launches_of, payloads_of, report};
use crate::kept_shell::docs_pipeline;
use crate::resume_helpers::{ev, lanes_of, resume};
use crate::shells_come_back::{restart, shell};

/// A subtask in a new worktree whose setup script runs in Terminal 1.
fn in_setup(f: &Fixture) -> Task {
    let parent = f.created(json!({ "title": "Export tasks" }));
    let child = f.created(json!({
        "title": "Part A", "parentId": parent.id, "agent": "claude-code",
    }));
    f.runner.run.setup_starts(&child);
    f.with_workspace(&child.id)
}

/// The mark that the command line of the script leaves in the output.
pub fn script_ends(f: &Fixture, id: &str, code: i64) {
    let mark = format!("done\r\n\x1b]2;natamux-setup-ended {code}\x07$ ");
    // It can come in two pieces.
    let (first, rest) = mark.split_at(16);
    for piece in [first, rest] {
        f.runner.run.on_output(id, "1", piece.as_bytes());
    }
    f.settle();
}

fn launches(f: &Fixture, id: &str) -> Vec<Value> {
    payloads_of(f, id, "agent.launched")
}

fn asked(f: &Fixture, id: &str) -> Value {
    let asked = f.last_of(id, "agent.asked").unwrap();
    assert_eq!(asked.source, "system");
    Value::Object(asked.payload)
}

#[test]
fn starts_the_agent_of_a_subtask_when_the_script_is_done() {
    let f = Fixture::new();
    let child = in_setup(&f);
    assert_ne!(child.state, TaskState::Running);
    assert!(launches(&f, &child.id).is_empty());

    script_ends(&f, &child.id, 0);

    assert_eq!(f.task(&child.id).state, TaskState::Running);
    assert_eq!(launches(&f, &child.id).len(), 1);
}

// The agent of a subtask started in a worktree whose setup script had failed.
#[test]
fn asks_the_owner_in_place_of_starting_the_agent_after_a_failed_script() {
    let f = Fixture::new();
    let child = in_setup(&f);

    script_ends(&f, &child.id, 7);

    assert_eq!(f.task(&child.id).state, TaskState::NeedsInput);
    assert!(launches(&f, &child.id).is_empty());
    let question = asked(&f, &child.id);
    assert_eq!(question["reason"], "setup-failed");
    let message = question["message"].as_str().unwrap();
    assert!(message.contains("failed with exit code 7"), "{message}");
    let warnings = payloads_of(&f, &child.id, "workspace.warning");
    assert_eq!(warnings.last().unwrap()["code"], 7);

    // The person fixed it.
    resume(&f, &child.id, json!({}));
    assert_eq!(launches(&f, &child.id).len(), 1);
    assert_eq!(f.task(&child.id).state, TaskState::Running);
}

#[test]
fn keeps_the_agent_a_start_by_hand_picked_until_the_script_is_done() {
    let f = Fixture::new();
    let child = in_setup(&f);
    let run = &f.runner.run;

    run.start_by_hand(&child.id, "codex", None, None).unwrap();
    f.settle();
    assert!(launches(&f, &child.id).is_empty());
    // The answer of the start says so: the CLI printed "Started" for an agent that waits.
    assert!(run.waits_for_setup(&child.id));
    script_ends(&f, &child.id, 0);
    assert!(!run.waits_for_setup(&child.id));

    let started = launches(&f, &child.id);
    assert_eq!(started.len(), 1);
    assert_eq!(started[0]["agent"], "codex");
}

// The prompt of a parent's agent must not read as the owner's once the script is done.
#[test]
fn keeps_who_gave_the_prompt_until_the_script_is_done() {
    let f = Fixture::new();
    let child = in_setup(&f);
    let parent = child.parent_id.as_deref();
    let prompt = Some("Use the v2 API");

    let run = &f.runner.run;
    let started = run
        .start_by(&child.id, "codex", prompt, None, parent)
        .unwrap();
    assert!(!started.queued);
    script_ends(&f, &child.id, 0);

    // The agent just started on the stage prompt, so the other one waits.
    assert_eq!(launches(&f, &child.id).len(), 1);
    let queued = f.last_of(&child.id, "task.messaged").unwrap();
    assert_eq!(queued.payload["text"], "Use the v2 API");
    assert_eq!(queued.payload["by"], "parent");
}

// Regression test: the caller of the start is gone, so the refused prompt was lost with no word.
#[test]
fn logs_a_prompt_that_is_refused_after_the_script() {
    let f = Fixture::new();
    let child = in_setup(&f);
    let run = &f.runner.run;
    // Natamux cannot tell when this agent is idle.
    let started = run.start_by(&child.id, "muse", Some("Use the v2 API"), None, None);
    assert!(!started.unwrap().queued);

    script_ends(&f, &child.id, 0);

    assert_eq!(launches(&f, &child.id).len(), 1);
    assert!(f.last_of(&child.id, "task.messaged").is_none());
    let warnings = payloads_of(&f, &child.id, "workspace.warning");
    let warning = warnings
        .iter()
        .find(|warning| warning["kind"] == "prompt-not-sent")
        .unwrap();
    let message = warning["message"].as_str().unwrap();
    assert!(message.contains("cannot tell when it is idle"), "{message}");
    assert!(message.ends_with("Prompt: Use the v2 API"), "{message}");
}

// `task create --start`: the script can fail before the request that made the worktree goes on.
#[test]
fn holds_the_start_that_made_the_worktree_when_its_script_failed_at_once() {
    let f = Fixture::new();
    let parent = f.created(json!({ "title": "Export tasks" }));
    let child = f.created(json!({ "title": "Part A", "parentId": parent.id }));
    let make = || {
        f.runner.run.setup_starts(&child);
        f.with_workspace(&child.id);
        script_ends(&f, &child.id, 1);
        Ok(())
    };
    let run = &f.runner.run;

    run.start_by_hand(&child.id, "codex", None, Some(&make))
        .unwrap();
    f.settle();

    assert!(launches(&f, &child.id).is_empty());
    assert_eq!(f.task(&child.id).state, TaskState::NeedsInput);

    // Start agent after the question: the person goes on all the same.
    run.start_by_hand(&child.id, "codex", None, None).unwrap();
    f.settle();
    assert_eq!(launches(&f, &child.id).len(), 1);
}

#[test]
fn asks_when_the_shell_closed_before_the_script_was_done() {
    let f = Fixture::new();
    let child = in_setup(&f);

    f.runner.run.setup_shell_closed(&child.id, "2");
    f.settle();
    assert_ne!(f.task(&child.id).state, TaskState::NeedsInput);
    f.runner.run.setup_shell_closed(&child.id, "1");
    f.settle();

    assert_eq!(f.task(&child.id).state, TaskState::NeedsInput);
    let question = asked(&f, &child.id);
    let message = question["message"].as_str().unwrap();
    assert!(message.contains("did not run to its end"), "{message}");
}

#[test]
fn asks_when_a_restart_ended_the_script() {
    let mut f = Fixture::new();
    let child = in_setup(&f);
    f.runner.stop();
    f.runner = f.make_runner(None);
    f.runner.start();

    f.runner.run.resume_agents();
    f.settle();

    assert_eq!(f.task(&child.id).state, TaskState::NeedsInput);
    assert!(launches(&f, &child.id).is_empty());
    assert_eq!(asked(&f, &child.id)["reason"], "setup-failed");
}

fn script_is_slow(f: &Fixture, id: &str) {
    f.runner.run.setup_slow(id);
    f.settle();
}

// A script that waited for input held its subtask for ever, and nobody was told.
#[test]
fn asks_about_a_script_that_does_not_end_and_starts_the_agent_when_it_does() {
    let f = Fixture::new();
    let child = in_setup(&f);

    script_is_slow(&f, &child.id);
    script_is_slow(&f, &child.id);

    assert_eq!(f.task(&child.id).state, TaskState::NeedsInput);
    assert!(launches(&f, &child.id).is_empty());
    assert_eq!(payloads_of(&f, &child.id, "agent.asked").len(), 1);
    let question = asked(&f, &child.id);
    assert_eq!(question["reason"], "setup-slow");
    let message = question["message"].as_str().unwrap();
    assert!(message.contains("still runs"), "{message}");

    script_ends(&f, &child.id, 0);
    assert_eq!(f.task(&child.id).state, TaskState::Running);
    assert_eq!(launches(&f, &child.id).len(), 1);

    // The time is up after the script ended: nothing to ask.
    script_is_slow(&f, &child.id);
    assert_eq!(f.task(&child.id).state, TaskState::Running);
}

#[test]
fn asks_again_when_a_slow_script_fails_or_a_restart_ends_it() {
    let f = Fixture::new();
    let child = in_setup(&f);
    script_is_slow(&f, &child.id);
    script_ends(&f, &child.id, 130);
    assert_eq!(f.task(&child.id).state, TaskState::NeedsInput);
    assert_eq!(asked(&f, &child.id)["reason"], "setup-failed");

    let mut f = Fixture::new();
    let child = in_setup(&f);
    script_is_slow(&f, &child.id);
    f.runner.run.forget_setups();
    restart(&mut f, &child.id, &[shell("1", None, None)]);
    f.runner.run.resume_agents();
    f.settle();
    assert_eq!(f.task(&child.id).state, TaskState::NeedsInput);
    assert_eq!(asked(&f, &child.id)["reason"], "setup-failed");
    assert!(launches(&f, &child.id).is_empty());
}

#[test]
fn a_person_goes_on_without_waiting_for_a_slow_script() {
    let f = Fixture::new();
    let child = in_setup(&f);
    script_is_slow(&f, &child.id);

    resume(&f, &child.id, json!({}));
    assert_eq!(launches(&f, &child.id).len(), 1);
    script_ends(&f, &child.id, 0);

    assert_eq!(launches(&f, &child.id).len(), 1);
    assert_eq!(f.task(&child.id).state, TaskState::Running);
}

#[test]
fn starts_the_agent_of_a_task_of_a_person_at_once_and_only_logs_a_failed_script() {
    let f = Fixture::new();
    let task = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    f.runner.run.setup_starts(&task);
    let task = f.with_workspace(&task.id);
    assert_eq!(task.state, TaskState::Running);

    script_ends(&f, &task.id, 7);

    assert_eq!(f.task(&task.id).state, TaskState::Running);
    let warnings = payloads_of(&f, &task.id, "workspace.warning");
    assert_eq!(warnings.last().unwrap()["kind"], "setup-failed");
    assert_eq!(warnings.last().unwrap()["code"], 7);
}

/// A subtask that is ready at `stage` and has no workspace yet.
pub fn subtask_at(f: &Fixture, stage: &str) -> Task {
    let parent = f.created(json!({ "title": "Export tasks" }));
    let child = f.created(json!({
        "title": "Part A", "parentId": parent.id, "agent": "claude-code",
    }));
    let ready = json!({ "to": "ready", "stage": stage });
    ev(f, &child.id, "human", "state.overridden", ready);
    f.task(&child.id)
}

// The hold kept the task's agent as if a person had picked it: Claude Code took over the stage.
#[test]
fn a_failed_stage_keeps_its_own_agent_when_a_start_that_names_none_waited_for_the_script() {
    let f = Fixture::new();
    docs_pipeline(&f, Some("--model gpt-5"), false);
    let child = subtask_at(&f, "implement");
    f.with_workspace(&child.id);
    report(&f, &child.id, "1");
    f.settle();
    let payload = json!({ "stage": "write-docs", "sessionId": "x-7" });
    ev(&f, &child.id, "agent", "agent.failed", payload);
    assert_eq!(f.task(&child.id).state, TaskState::Failed);
    f.remove_workspace(&child.id);
    let make = || {
        f.runner.run.setup_starts(&child);
        f.with_workspace(&child.id);
        Ok(())
    };
    let run = &f.runner.run;

    run.start_by_hand(&child.id, Pick::default(), None, Some(&make))
        .unwrap();
    f.settle();
    assert!(run.waits_for_setup(&child.id));
    assert_eq!(launches(&f, &child.id).len(), 2);
    script_ends(&f, &child.id, 0);

    assert_eq!(f.task(&child.id).state, TaskState::Running);
    let resumed = payloads_of(&f, &child.id, "agent.resumed");
    assert_eq!(resumed, [json!({ "stage": "write-docs" })]);
    assert_eq!(launches_of(&f, &child.id, "claude-code").len(), 1);
    assert_eq!(launches_of(&f, &child.id, "codex").len(), 2);
    let script = f.launch_script(&child.id, "7");
    assert!(script.contains("'--model' 'gpt-5'"), "{script}");
}

/// The script of a subtask runs, and the group `code` and `notes` waits for it.
fn group_in_setup(f: &Fixture) -> Task {
    let lane = |id: &str| Stage::new(id, StageKind::Agent, Gate::Auto);
    f.settings.lock().unwrap().stages = vec![
        Step::Group(StageGroup {
            id: "build".into(),
            name: None,
            parallel: vec![lane("code"), lane("notes")],
        }),
        Step::Stage(Stage::new("release", StageKind::Release, Gate::Manual)),
    ];
    let child = subtask_at(f, "build");
    f.runner.run.setup_starts(&child);
    f.with_workspace(&child.id)
}

// Resume gave the pick to the whole task: Codex became its agent.
#[test]
fn a_pick_for_one_stage_while_the_script_runs_stays_with_it_after_the_question() {
    let f = Fixture::new();
    let child = group_in_setup(&f);
    let pick = Pick {
        agent: Some("codex"),
        stage: Some("code"),
    };
    let run = &f.runner.run;
    run.start_by_hand(&child.id, pick, None, None).unwrap();
    f.settle();
    script_ends(&f, &child.id, 7);
    assert!(launches(&f, &child.id).is_empty());

    resume(&f, &child.id, json!({ "stage": "code" }));

    let codex = launches_of(&f, &child.id, "codex");
    assert_eq!(codex.len(), 1);
    assert_eq!(codex[0]["stage"], "code");
    assert_eq!(f.task(&child.id).agent.as_deref(), Some("claude-code"));
}

#[test]
fn a_pick_after_the_question_is_for_the_named_stage_of_the_group_only() {
    let f = Fixture::new();
    let child = group_in_setup(&f);
    script_ends(&f, &child.id, 7);
    let asks = json!({ "code": "needs-input", "notes": "needs-input" });
    assert_eq!(lanes_of(&f, &child.id), asks);

    let pick = Pick {
        agent: Some("codex"),
        stage: Some("code"),
    };
    let run = &f.runner.run;
    run.start_by_hand(&child.id, pick, None, None).unwrap();
    f.settle();

    let codex = launches_of(&f, &child.id, "codex");
    assert_eq!(codex.len(), 1);
    assert_eq!(codex[0]["stage"], "code");
    assert_eq!(launches_of(&f, &child.id, "claude-code").len(), 1);
    assert_eq!(f.task(&child.id).agent.as_deref(), Some("claude-code"));

    // It stands for the round: Resume starts it again.
    let payload = json!({ "stage": "code", "sessionId": "c-1" });
    ev(&f, &child.id, "agent", "agent.finished", payload);
    f.terminals.close(&child.id);
    resume(&f, &child.id, json!({ "stage": "code" }));
    assert_eq!(launches_of(&f, &child.id, "codex").len(), 2);
}
