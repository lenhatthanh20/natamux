//! What a stage types to its agent that runs waits until the terminal is free: no unsent text, no
//! prompt that Esc put back, no dialog, no menu of the plan limit, no agent that still loads. The
//! hooks, the terminals and the stages together. The typing queue is in `prompt_back.rs`.

use std::sync::Arc;

use natamux_daemon::agents::hook_service::{HookOptions, HookService};
use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::stages::act::StageActionInput;
use natamux_daemon::stages::cut_turns::CUT_PROMPT;
use natamux_daemon::stages::launcher::GO_ON_PROMPT;
use natamux_proto::stages::schema::{Gate, Stage, StageKind};
use natamux_proto::tasks::task::TaskState;
use natamux_stages::actions::StageAction;
use natamux_stages::checks::Ran;
use serde_json::{Value, json};

use crate::context::{act_to, payloads_of, report, set_stages};
use crate::resume_helpers::{last_pty, resume, script_has};
use crate::shells_come_back::{restart, shell};
use crate::{FakePty, Fixture, expect_submitted};

const PASTE: &str = "\x1b[200~";
const STAGE_PROMPT: &str = "Task: Export";
/// Longer than the hold after the owner's last key, and than the pause before the Enter.
const A_WHILE: u64 = 9;

struct Live {
    f: Fixture,
    scheduler: Arc<Scheduler>,
    hooks: HookService,
    id: String,
    pty: FakePty,
}

/// Claude Code just started on a stage: Spec, then Implement with a check, in Terminal 1.
fn starting_on(stage: &str) -> Live {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let implement = Stage {
        check: Some("make test".into()),
        ..Stage::new("implement", StageKind::Agent, Gate::Auto)
    };
    set_stages(
        &f,
        vec![
            Stage::new("spec", StageKind::Agent, Gate::Auto),
            implement,
            Stage::new("review", StageKind::Review, Gate::Manual),
        ],
    );
    let id = f.implementing(stage).id;
    let pty = f.pty(0);
    pty.set_program(Some("node"));
    let options = HookOptions {
        bus: Some(Arc::clone(&f.bus)),
        workspace_changed: None,
        session_seen: None,
        signal_seen: None,
        usage_seen: None,
        home: f.home.clone(),
    };
    let hooks = HookService::new(f.tasks.clone(), Arc::new(f.runner.clone()), options);
    Live {
        f,
        scheduler,
        hooks,
        id,
        pty,
    }
}

/// The agent is up, and works.
fn at_work_on(stage: &str) -> Live {
    let at = starting_on(stage);
    at.wait(10);
    at.hook("UserPromptSubmit", json!({ "prompt": "Start" }));
    at
}

impl Live {
    fn hook(&self, name: &str, mut raw: Value) {
        raw["hook_event_name"] = json!(name);
        raw["session_id"] = json!("s-1");
        let hooks = &self.hooks;
        let handled = hooks.handle("claude-code", &raw, Some(&self.id), Some("1"));
        handled.unwrap();
        self.f.settle();
    }

    /// The runner looks at a text that waits on a thread of its own, so it settles each second.
    fn wait(&self, seconds: u64) {
        for _ in 0..seconds {
            self.scheduler.advance(1_000);
            self.f.settle();
        }
    }

    fn owner_types(&self, keys: &str) {
        self.f.terminals.input(&self.id, "1", None, keys);
    }

    /// How often a paste that starts with `text` went into the first terminal.
    fn pasted(&self, text: &str) -> usize {
        let typed = self.pty.written().concat();
        typed.matches(&format!("{PASTE}{text}")).count()
    }

    fn state(&self) -> TaskState {
        self.f.task(&self.id).state
    }

    fn approve(&self) {
        act_to(&self.f, &self.id, StageAction::Approve, None, None);
        let task = self.f.task(&self.id);
        assert_eq!(task.stage, "implement");
        assert_eq!(task.state, TaskState::Running);
    }

    fn send_back_to_spec(&self) -> Result<(), String> {
        let input = StageActionInput {
            to: Some("spec".into()),
            ..StageActionInput::default()
        };
        let run = &self.f.runner.run;
        let sent = run.act(&self.id, StageAction::Reopen, &input);
        self.f.settle();
        sent.map(drop).map_err(|error| error.to_string())
    }

    /// The agent took the place of the one in the menu, which got no text.
    fn expect_started_again(&self, text: &str) {
        assert!(self.pty.killed());
        assert_eq!(self.pasted(""), 0);
        assert!(script_has(&self.f, &self.id, "1", text));
    }
}

/// Regression test: the go-on text went in behind the stopped prompt, and its Enter sent both.
#[test]
fn resume_types_nothing_behind_a_prompt_that_esc_put_back() {
    let at = at_work_on("spec");
    let prompt = json!({ "prompt": "Delete the old migrations" });
    at.hook("UserPromptSubmit", prompt);
    at.hook("Interrupt", json!({ "source": "user", "reason": "stop" }));
    assert_eq!(at.state(), TaskState::Idle);

    // The click is refused with a text.
    let run = &at.f.runner.run;
    let refused = run.refuse_held_resume(&at.id, Some("spec"), None);
    let why = refused.unwrap_err().to_string();
    assert!(why.contains("unsent text"), "{why}");
    // One that came in anyway waits.
    resume(&at.f, &at.id, json!({ "stage": "spec" }));
    at.wait(A_WHILE);
    assert_eq!(at.pasted(""), 0);

    at.owner_types("\x15");
    at.wait(A_WHILE);
    expect_submitted(&at.pty, GO_ON_PROMPT);
    assert_eq!(at.pasted(GO_ON_PROMPT), 1);
}

/// The agent used a tool since its prompt, so Esc puts nothing back.
#[test]
fn resume_types_at_once_after_an_esc_that_leaves_the_input_box_empty() {
    let at = at_work_on("spec");
    at.hook("PostToolUse", json!({ "tool_name": "Read" }));
    at.hook("Interrupt", json!({ "source": "user", "reason": "stop" }));

    let run = &at.f.runner.run;
    run.refuse_held_resume(&at.id, Some("spec"), None).unwrap();
    resume(&at.f, &at.id, json!({ "stage": "spec" }));

    at.wait(1);
    expect_submitted(&at.pty, GO_ON_PROMPT);
}

/// Regression test: the prompt of the next stage joined the owner's line, and both were sent.
#[test]
fn a_stage_prompt_waits_for_unsent_text_then_asks_and_goes_in_with_resume() {
    let at = at_work_on("spec");
    at.hook("Stop", json!({}));
    at.owner_types("half a sen");
    at.approve();

    at.wait(50);
    assert_eq!(at.pasted(""), 0);
    assert_eq!(at.state(), TaskState::Running);
    at.wait(15);
    assert_eq!(at.state(), TaskState::NeedsInput);
    let asked = payloads_of(&at.f, &at.id, "agent.asked").pop().unwrap();
    assert_eq!(asked["reason"], "prompt-not-sent");
    let message = asked["message"].as_str().unwrap();
    assert!(message.contains("unsent text"), "{message}");
    assert_eq!(at.pasted(""), 0);

    at.owner_types("\x15");
    resume(&at.f, &at.id, json!({ "stage": "implement" }));
    at.wait(A_WHILE);
    expect_submitted(&at.pty, STAGE_PROMPT);
    assert_eq!(at.state(), TaskState::Running);

    // The next Resume only tells the agent to go on.
    at.hook("UserPromptSubmit", json!({ "prompt": STAGE_PROMPT }));
    at.hook("Stop", json!({}));
    resume(&at.f, &at.id, json!({ "stage": "implement" }));
    at.wait(A_WHILE);
    assert_eq!(at.pasted(STAGE_PROMPT), 1);
    assert_eq!(at.pasted(GO_ON_PROMPT), 1);

    // The agent got the prompt, so a Resume at its dialog types nothing and has no reason to fail.
    at.hook("UserPromptSubmit", json!({ "prompt": GO_ON_PROMPT }));
    at.hook("PermissionRequest", json!({ "tool_name": "Bash" }));
    assert_eq!(at.state(), TaskState::NeedsInput);
    let run = &at.f.runner.run;
    run.refuse_held_resume(&at.id, Some("implement"), None)
        .unwrap();
}

/// Regression test: the stage waited for the owner already, so its question about the prompt was
/// refused, and Resume started the agent again with no prompt.
#[test]
fn resume_types_a_stage_prompt_that_was_not_sent_while_the_stage_waited_already() {
    let at = at_work_on("spec");
    at.hook("PermissionRequest", json!({ "tool_name": "Bash" }));
    at.approve();
    at.hook("PermissionRequest", json!({ "tool_name": "Read" }));
    assert_eq!(at.state(), TaskState::NeedsInput);

    at.f.terminals.close(&at.id);
    at.wait(4);
    let stored = at.f.tasks.list_events(&at.id).unwrap().pop().unwrap();
    assert_eq!(stored.event.payload["reason"], "prompt-not-sent");
    assert!(!stored.accepted);

    resume(&at.f, &at.id, json!({ "stage": "implement" }));
    assert_eq!(at.state(), TaskState::Running);
    assert!(script_has(&at.f, &at.id, "1", "--resume 's-1'"));
    assert!(script_has(&at.f, &at.id, "1", STAGE_PROMPT));
}

/// Regression test: a text that waits lived in memory only. After a restart, Resume told the agent
/// to go on with the stage before.
#[test]
fn a_stage_prompt_that_waits_outlives_a_restart_and_keeps_its_slot() {
    let mut at = at_work_on("spec");
    at.hook("Stop", json!({}));
    at.owner_types("half a sen");
    at.approve();
    at.f.settings.lock().unwrap().agents.max_running_agents = Some(1);
    let other = at.f.implementing("implement").id;
    let other_waits = |f: &Fixture| f.task(&other).waits_for_slot();
    assert!(other_waits(&at.f));

    at.f.runner.run.tell_held_lines();
    at.f.settle();
    assert_eq!(at.state(), TaskState::NeedsInput);
    assert!(other_waits(&at.f));

    let shells = [shell("1", Some("claude-code"), Some("s-1"))];
    restart(&mut at.f, &at.id, &shells);
    at.f.runner.run.resume_agents();
    at.f.settle();
    at.pty = last_pty(&at.f);
    at.pty.set_program(Some("node"));
    at.wait(10);
    assert_eq!(at.state(), TaskState::NeedsInput);
    assert!(script_has(&at.f, &at.id, "1", "--resume 's-1'"));
    assert!(payloads_of(&at.f, &at.id, "agent.interrupted").is_empty());
    assert!(other_waits(&at.f));

    resume(&at.f, &at.id, json!({ "stage": "implement" }));
    at.wait(A_WHILE);
    expect_submitted(&at.pty, STAGE_PROMPT);
    assert_eq!(at.pasted(CUT_PROMPT), 0);
    assert!(other_waits(&at.f));
}

/// Regression test: the Enter of the prompt gave the permission.
#[test]
fn a_stage_prompt_waits_until_the_dialog_is_answered() {
    let at = at_work_on("spec");
    at.hook("PermissionRequest", json!({ "tool_name": "Bash" }));
    assert_eq!(at.state(), TaskState::NeedsInput);
    at.approve();
    at.wait(A_WHILE);
    assert_eq!(at.pasted(""), 0);

    at.owner_types("1");
    at.hook("PostToolUse", json!({ "tool_name": "Bash" }));
    at.wait(A_WHILE);
    expect_submitted(&at.pty, STAGE_PROMPT);
    assert_eq!(at.pasted(STAGE_PROMPT), 1);
}

#[test]
fn a_person_cannot_send_back_to_an_agent_that_shows_a_dialog_or_holds_unsent_text() {
    for (hook, keys, reason) in [
        ("PermissionRequest", "", "waits on a dialog"),
        ("Stop", "half a sen", "unsent text"),
    ] {
        let at = at_work_on("spec");
        at.hook(hook, json!({}));
        at.owner_types(keys);
        let before = at.state();

        let why = at.send_back_to_spec().unwrap_err();

        assert!(why.contains(reason), "{why}");
        assert_eq!(at.state(), before);
        assert!(payloads_of(&at.f, &at.id, "stage.reopened").is_empty());
        assert_eq!(at.pasted(""), 0);
    }
}

#[test]
fn a_stage_prompt_waits_while_the_agent_loads() {
    let at = starting_on("spec");
    at.hook("Stop", json!({}));
    at.approve();
    at.wait(5);
    assert_eq!(at.pasted(""), 0);

    at.wait(A_WHILE);
    expect_submitted(&at.pty, STAGE_PROMPT);
}

#[test]
fn failed_checks_wait_for_unsent_text() {
    let at = at_work_on("implement");
    at.f.set_run_command(|_, _| Ran {
        code: 1,
        output: "tests failed".into(),
    });
    at.owner_types("half a sen");
    report(&at.f, &at.id, "1");
    at.wait(A_WHILE);
    assert_eq!(at.pasted(""), 0);

    at.owner_types("\x15");
    at.wait(A_WHILE);
    expect_submitted(&at.pty, "The checks of this stage failed");
}

/// Regression test: a text and its Enter went into the menu of the plan limit, where a line can
/// cost money. Only a planned resume kept away from it.
#[test]
fn at_the_menu_of_a_plan_limit_the_agent_starts_again_with_the_text() {
    let at_limit = || {
        let at = at_work_on("spec");
        at.hook("StopFailure", json!({ "error": "rate_limit" }));
        assert_eq!(at.state(), TaskState::Failed);
        at
    };

    let at = at_limit();
    let run = &at.f.runner.run;
    run.refuse_held_resume(&at.id, Some("spec"), None).unwrap();
    resume(&at.f, &at.id, json!({ "stage": "spec" }));
    at.expect_started_again(GO_ON_PROMPT);
    at.expect_started_again("--resume 's-1'");

    let at = at_limit();
    let run = &at.f.runner.run;
    let started = run.start_by(&at.id, "claude-code", Some("Use the v2 API"), None, None);
    assert!(!started.unwrap().queued);
    at.expect_started_again("Use the v2 API");
    at.expect_started_again("--resume 's-1'");

    let at = at_limit();
    at.send_back_to_spec().unwrap();
    at.expect_started_again(STAGE_PROMPT);
}

/// Regression test: a digit that picked a line of a menu counted as unsent text for good.
#[test]
fn a_key_that_answers_a_menu_leaves_no_unsent_text() {
    for key in ["1", "y", "\x1b"] {
        let at = at_work_on("spec");
        at.hook("PermissionRequest", json!({ "tool_name": "Bash" }));
        let hold = || at.f.terminals.typing_hold(&at.id, "1");
        assert!(hold().is_some());
        at.owner_types(key);
        if key != "\x1b" {
            at.hook("PostToolUse", json!({ "tool_name": "Bash" }));
        }
        at.wait(4);
        assert_eq!(hold(), None, "{key:?}");
    }
}
