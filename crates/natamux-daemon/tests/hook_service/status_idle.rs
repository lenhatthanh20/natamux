//! Claude Code runs no hook when Esc stops its turn: it says on its terminal that it is idle.

use natamux_agents::hooks::Signal;

use super::*;

struct Idle {
    fx: Fx,
    service: HookService,
    /// The signals the idle pause gets.
    signals: Arc<Mutex<Vec<Signal>>>,
    task: String,
}

/// A task whose Claude Code got a prompt in terminal 1.
fn working() -> Idle {
    let fx = Fx::new();
    let signals: Arc<Mutex<Vec<Signal>>> = Arc::default();
    let record = Arc::clone(&signals);
    let mut options = fx.options(false);
    options.signal_seen = Some(Arc::new(move |_: &str, _: &str, signal: Signal| {
        record.lock().unwrap().push(signal);
    }));
    let service = fx.service_with(Arc::new(NoStages), options);
    let task = fx.make("Fix it").id;
    fx.workspace(&task, Some("/work/T-0001"));
    let idle = Idle {
        fx,
        service,
        signals,
        task,
    };
    idle.send("UserPromptSubmit");
    assert_eq!(idle.state(), TaskState::Running);
    idle
}

impl Idle {
    fn send(&self, name: &str) {
        let raw = hook(name, json!({}));
        claude(&self.service, &self.task, &raw, Some("1"));
    }

    fn says_idle(&self) {
        self.service.status_idle(&self.task, "1").unwrap();
    }

    fn state(&self) -> TaskState {
        self.fx.state(&self.task)
    }

    /// The state and the number of events, which a report that says nothing new leaves alone.
    fn now(&self) -> (TaskState, usize) {
        (self.state(), self.fx.event_count(&self.task))
    }
}

/// Regression: a turn stopped with Esc left the task running until the next prompt.
#[test]
fn a_turn_that_ended_with_no_hook_goes_idle() {
    let i = working();
    let tool = json!({ "tool_name": "Bash", "tool_input": { "command": "make test" } });
    let before_tool = hook("PreToolUse", tool);
    claude(&i.service, &i.task, &before_tool, Some("1"));
    assert!(line(&i.service, &i.task, "1").is_some());

    i.says_idle();

    assert_eq!(i.state(), TaskState::Idle);
    assert_eq!(i.fx.kinds(&i.task).last().unwrap(), "agent.finished");
    let payload = i.fx.last_payload(&i.task);
    assert_eq!(payload["hook"], "ProgramStatus");
    assert_eq!(payload["stage"], json!(i.fx.task(&i.task).stage));
    assert_eq!(line(&i.service, &i.task, "1"), None);
    // The pause ends the shell of an agent whose turn ended, and what the agent left in the
    // background is not known here.
    let last = i.signals.lock().unwrap().last().copied();
    assert_eq!(last, Some(Signal::TurnPaused));

    let told = i.now();
    i.says_idle();
    assert_eq!(i.now(), told);

    i.send("UserPromptSubmit");
    assert_eq!(i.state(), TaskState::Running);
}

#[test]
fn only_a_lane_at_work_changes() {
    for (name, state) in [
        ("Stop", TaskState::Idle),
        ("PermissionRequest", TaskState::NeedsInput),
        ("StopFailure", TaskState::Failed),
    ] {
        let i = working();
        i.send(name);
        let before = i.now();
        assert_eq!(before.0, state, "{name}");
        i.says_idle();
        assert_eq!(i.now(), before, "{name}");
    }
}

#[test]
fn a_stage_already_reported_done_keeps_running_its_checks() {
    let i = working();
    let stage = i.fx.task(&i.task).stage;
    let done = json!({
        "source": "agent", "type": "stage.reported", "payload": { "stage": stage },
    });
    i.fx.apply(&i.task, done);
    let before = i.now();

    i.says_idle();

    assert_eq!(i.now(), before);
    assert_eq!(before.0, TaskState::Running);
}
