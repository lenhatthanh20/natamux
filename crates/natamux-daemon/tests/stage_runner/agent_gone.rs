//! Agents that end, or never come up, with nobody told (`AgentGone`), beside a real stage runner.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use natamux_daemon::agents::agent_gone::{AgentGone, AgentGoneOptions};
use natamux_daemon::agents::runner::AgentLaunch;
use natamux_daemon::shared::scheduler::Scheduler;
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::json;

use crate::Fixture;
use crate::resume_helpers::{ev, event_count, last_event, last_pty};

const MINUTE: u64 = 60_000;

struct Watch {
    f: Fixture,
    task: Task,
    scheduler: Arc<Scheduler>,
    gone: Arc<AgentGone>,
    asleep: Arc<AtomicBool>,
    screen: Arc<Mutex<String>>,
}

/// The spec agent of a task runs in Terminal 1, and its launch is watched.
fn watch(agent: &str, prompted: bool) -> Watch {
    let f = Fixture::new();
    let made = f.created(json!({ "title": "Export tasks", "agent": agent }));
    let task = f.with_workspace(&made.id);
    assert_eq!(task.state, TaskState::Running);
    last_pty(&f).set_program(Some("node"));
    let scheduler = Scheduler::manual();
    let (runs, processes) = (f.runner.clone(), f.terminals.clone());
    let asleep = Arc::new(AtomicBool::new(false));
    let screen = Arc::new(Mutex::new(String::from("Working")));
    let (sleeps, shown) = (Arc::clone(&asleep), Arc::clone(&screen));
    let gone = AgentGone::new(AgentGoneOptions {
        scheduler: Arc::clone(&scheduler),
        minute_ms: MINUTE,
        tasks: f.tasks.clone(),
        agent_runs: Arc::new(move |task_id: &str, terminal: &str| {
            runs.run.agent_runs(task_id, terminal)
        }),
        commands: Arc::new(move |task_id: &str, terminal: &str| {
            processes.commands(task_id, terminal)
        }),
        asleep: Arc::new(move |_: &str, _: &str| sleeps.load(Ordering::SeqCst)),
        screen_of: Arc::new(move |_: &str, _: &str| Some(shown.lock().unwrap().clone())),
    });
    gone.start();
    gone.note_launch(&AgentLaunch {
        task_id: task.id.clone(),
        terminal: "1".into(),
        agent: agent.into(),
        program: agent.into(),
        session: None,
        restored: false,
        model: None,
        prompted,
    });
    Watch {
        f,
        task,
        scheduler,
        gone,
        asleep,
        screen,
    }
}

impl Watch {
    fn minutes_pass(&self, minutes: u64) {
        for _ in 0..minutes {
            self.f.advance(MINUTE as i64);
            self.scheduler.advance(MINUTE);
        }
    }

    /// The agent ends: only its shell is left.
    fn agent_ends(&self) {
        last_pty(&self.f).set_program(Some("bash"));
    }

    fn state(&self) -> TaskState {
        self.f.task(&self.task.id).state
    }

    fn told(&self, kind: &str) -> usize {
        let events = self.f.task_events(&self.task.id);
        events.iter().filter(|event| event.kind == kind).count()
    }
}

// An agent that ended with code 0, by /exit or by a kill left a lane that looked at work.
#[test]
fn asks_for_you_once_when_an_agent_ended_with_no_error() {
    let w = watch("claude-code", true);
    w.gone.note_hook(&w.task.id, "1");
    w.minutes_pass(3);
    assert_eq!(w.told("agent.gone"), 0);

    w.agent_ends();
    w.minutes_pass(2);

    // Asked, not failed: a person may have stopped it.
    assert_eq!(w.state(), TaskState::NeedsInput);
    let gone = w.f.last_of(&w.task.id, "agent.gone").unwrap();
    assert_eq!(gone.source, "system");
    assert_eq!(gone.payload["reason"], "exited");
    assert_eq!(gone.payload["stage"], "spec");
    let (accepted, kind, asked) = last_event(&w.f, &w.task.id);
    assert!(accepted);
    assert_eq!(kind, "agent.asked");
    assert_eq!(asked["reason"], "agent.gone");
    let message = asked["message"].as_str().unwrap();
    assert!(message.contains("Terminal 1 ended"), "{message}");

    // Nothing starts again, and nothing is told twice.
    let ptys = w.f.ptys().len();
    w.minutes_pass(5);
    assert_eq!(w.told("agent.gone"), 1);
    assert_eq!(w.f.ptys().len(), ptys);
}

#[test]
fn says_that_an_agent_never_came_up() {
    let w = watch("copilot", true);
    w.f.terminals.close(&w.task.id);

    w.minutes_pass(2);

    let gone = w.f.last_of(&w.task.id, "agent.gone").unwrap();
    assert_eq!(gone.payload["reason"], "never-started");
    assert_eq!(w.state(), TaskState::NeedsInput);
}

// The CLI under an agent that is a shell script leaves only a shell in the foreground.
#[test]
fn leaves_an_agent_that_is_a_shell_script_while_it_runs() {
    let w = watch("copilot", true);
    w.agent_ends();
    let shows = |lines: &[&str]| {
        let lines = lines.iter().map(|line| line.to_string()).collect();
        last_pty(&w.f).state().command_lines = Some(lines);
    };
    shows(&["/bin/bash /usr/local/bin/copilot --banner", "sleep 60"]);
    w.minutes_pass(3);
    assert_eq!(w.told("agent.gone"), 0);

    // What the agent or the shell left there is not the agent.
    shows(&["sleep 60"]);
    w.minutes_pass(2);
    assert_eq!(w.told("agent.gone"), 1);
}

#[test]
fn leaves_a_paused_agent_and_one_that_reported_its_stage_done() {
    let w = watch("claude-code", true);
    w.gone.note_hook(&w.task.id, "1");
    w.asleep.store(true, Ordering::SeqCst);
    w.agent_ends();
    w.minutes_pass(3);
    assert_eq!(w.state(), TaskState::Running);

    let w = watch("claude-code", true);
    w.gone.note_hook(&w.task.id, "1");
    let done = json!({ "stage": "spec" });
    ev(&w.f, &w.task.id, "agent", "stage.reported", done);
    w.agent_ends();
    w.minutes_pass(3);
    assert_eq!(w.told("agent.gone"), 0);
}

#[test]
fn leaves_the_shells_that_the_shutdown_ends() {
    let w = watch("claude-code", true);
    w.minutes_pass(1);
    let before = event_count(&w.f, &w.task.id);

    w.gone.stop();
    w.f.terminals.close(&w.task.id);
    w.minutes_pass(3);
    w.gone.check();
    w.gone.check();

    assert_eq!(event_count(&w.f, &w.task.id), before);
}

// A first prompt lost at an update screen left the subtask at work all night.
#[test]
fn asks_for_you_when_no_hook_confirms_the_start() {
    let w = watch("codex", true);
    w.minutes_pass(1);
    // Its screen still changes: it may only be slow.
    *w.screen.lock().unwrap() = "Update available\nPress Enter to continue".into();
    w.minutes_pass(1);
    assert_eq!(w.state(), TaskState::Running);

    w.minutes_pass(3);

    assert_eq!(w.state(), TaskState::NeedsInput);
    assert_eq!(w.told("agent.unconfirmed"), 1);
    let silent = w.f.last_of(&w.task.id, "agent.unconfirmed").unwrap();
    assert_eq!(
        silent.payload["lastOutput"],
        "Update available\nPress Enter to continue"
    );
    let asked = w.f.last_of(&w.task.id, "agent.asked").unwrap();
    let message = asked.payload["message"].as_str().unwrap();
    assert!(message.contains("not confirmed"), "{message}");
    // The screen can hold anything, so it is never typed to the parent.
    assert!(!message.contains("Update available"), "{message}");
}

#[test]
fn asks_nothing_of_an_agent_that_works_or_that_has_no_hooks_or_no_prompt() {
    let heard = watch("codex", true);
    heard.gone.note_hook(&heard.task.id, "1");
    for w in [heard, watch("copilot", true), watch("codex", false)] {
        w.minutes_pass(5);
        assert_eq!(w.state(), TaskState::Running, "{:?}", w.task.agent);
        assert_eq!(w.told("agent.unconfirmed"), 0);
    }
}
