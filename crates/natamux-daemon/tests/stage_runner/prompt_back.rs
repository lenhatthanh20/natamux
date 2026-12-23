//! Esc in Claude Code before any answer puts the stopped prompt back into its input box. A line of
//! the typing queue must not join it there: the hooks, the terminals and the queue together.

use std::sync::Arc;

use natamux_agents::hooks::Signal;
use natamux_daemon::agents::hook_service::{HookOptions, HookService};
use natamux_daemon::agents::notice_shells::MainShells;
use natamux_daemon::agents::notices::{HOLD_MS, NoticeOptions, NoticeQueue};
use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::terminals::open_shells::{OpenShells, OpenShellsOptions};
use natamux_proto::tasks::task::TaskState;
use serde_json::{Value, json};

use crate::context::payloads_of;
use crate::{FakePty, Fixture, expect_submitted};

const PROMPT: &str = "Use the v2 API";

struct Stopped {
    f: Fixture,
    scheduler: Arc<Scheduler>,
    /// Keeps the queue alive too.
    hooks: HookService,
    id: String,
    pty: FakePty,
}

fn notice_queue(f: &Fixture, scheduler: &Arc<Scheduler>) -> Arc<NoticeQueue> {
    let open_shells = OpenShells::new(OpenShellsOptions {
        data_dir: f.data_dir.clone(),
        terminals: Arc::new(f.terminals.clone()),
        bus: Arc::clone(&f.bus),
        scheduler: Arc::clone(scheduler),
        is_ended: Arc::new(|_| false),
        agent_runs: None,
        agent_in: None,
        save: None,
    });
    NoticeQueue::new(NoticeOptions {
        scheduler: Arc::clone(scheduler),
        bus: Arc::clone(&f.bus),
        shells: Arc::new(MainShells {
            terminals: f.terminals.clone(),
            open_shells,
            stages: f.runner.clone(),
            tasks: f.tasks.clone(),
        }),
        tasks: Arc::new(f.tasks.clone()),
        data_dir: f.data_dir.clone(),
        stalls: None,
    })
}

/// A Claude Code that is owed a line, and whose turn the owner stopped with Esc.
fn stopped() -> Stopped {
    let scheduler = Scheduler::manual();
    let f = Fixture::on(scheduler.clone());
    let task = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    let id = f.with_workspace(&task.id).id;
    let pty = f.pty(0);
    pty.set_program(Some("node"));
    scheduler.advance(10_000);
    let queue = notice_queue(&f, &scheduler);
    queue.start();
    let signal_seen = move |task: &str, terminal: &str, signal: Signal| {
        if signal == Signal::Prompt {
            queue.note_prompt(task, terminal);
        }
    };
    let options = HookOptions {
        bus: Some(Arc::clone(&f.bus)),
        workspace_changed: None,
        session_seen: None,
        signal_seen: Some(Arc::new(signal_seen)),
        usage_seen: None,
        home: f.home.clone(),
    };
    let hooks = HookService::new(f.tasks.clone(), Arc::new(f.runner.clone()), options);
    let at = Stopped {
        f,
        scheduler,
        hooks,
        id,
        pty,
    };
    at.hook("UserPromptSubmit", json!({ "prompt": "Refactor it all" }));
    let run = &at.f.runner.run;
    let started = run.start_by(&at.id, "claude-code", Some(PROMPT), None, None);
    assert!(started.unwrap().queued);
    at.hook("Interrupt", json!({ "source": "user", "reason": "stop" }));
    assert_eq!(at.f.task(&at.id).state, TaskState::Idle);
    at
}

impl Stopped {
    /// A hook of the Claude Code in Terminal 1, and what the queue does after it.
    fn hook(&self, name: &str, mut raw: Value) {
        raw["hook_event_name"] = json!(name);
        let hooks = &self.hooks;
        let handled = hooks.handle("claude-code", &raw, Some(&self.id), Some("1"));
        handled.unwrap();
        self.wait(0);
    }

    fn wait(&self, ms: u64) {
        self.f.settle();
        self.scheduler.advance(ms);
    }

    fn expect_held(&self) {
        self.wait(HOLD_MS * 3);
        assert!(!self.pty.written().concat().contains(PROMPT));
        let held = payloads_of(&self.f, &self.id, "notice.held");
        assert_eq!(held.last().unwrap()["reason"], "unsent-text");
    }

    fn expect_typed(&self) {
        // Longer than the pause before the Enter.
        self.wait(HOLD_MS + 1_000);
        expect_submitted(&self.pty, &format!("Message from the owner: {PROMPT}"));
    }
}

#[test]
fn a_line_waits_for_the_next_prompt_after_esc() {
    let at = stopped();
    at.expect_held();

    at.hook("UserPromptSubmit", json!({ "prompt": "Only the export" }));
    let done = json!({ "last_assistant_message": "Done." });
    at.hook("Stop", done);

    at.expect_typed();
}

#[test]
fn a_line_goes_in_once_the_owner_empties_the_input_box() {
    let at = stopped();
    at.expect_held();

    at.f.terminals.input(&at.id, "1", None, "\x15");

    at.expect_typed();
}
