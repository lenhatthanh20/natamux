use super::*;

const ASKS: &str = "\x1b]7501;?\x07";
const IDLE: &str = "\x1b]7501;state=idle\x07";
const WORKING: &str = "\x1b]7501;state=working\x07";

struct Fx {
    statuses: ProgramStatuses,
    scheduler: Arc<Scheduler>,
    /// "answer T-1/1" and "idle T-1/1", in order.
    calls: Arc<Mutex<Vec<String>>>,
    runs: Arc<Mutex<bool>>,
}

fn launch(agent: &str, terminal: &str) -> AgentLaunch {
    AgentLaunch {
        task_id: "T-1".into(),
        terminal: terminal.into(),
        agent: agent.into(),
        program: agent.into(),
        session: None,
        restored: false,
        model: None,
        prompted: true,
    }
}

/// Claude Code, started by Natamux in terminal 1 of T-1.
fn fixture() -> Fx {
    let calls: Arc<Mutex<Vec<String>>> = Arc::default();
    let runs = Arc::new(Mutex::new(true));
    let scheduler = Scheduler::manual();
    let note = |what: &'static str| -> Arc<InTerminal> {
        let calls = Arc::clone(&calls);
        Arc::new(move |task_id: &str, terminal: &str| {
            let call = format!("{what} {task_id}/{terminal}");
            calls.lock().unwrap().push(call);
        })
    };
    let running = Arc::clone(&runs);
    let statuses = ProgramStatuses::default();
    statuses.link(StatusLinks {
        scheduler: Arc::clone(&scheduler),
        answer: note("answer"),
        runs: Arc::new(move |_: &str, _: &str| *running.lock().unwrap()),
        idle: note("idle"),
    });
    statuses.note_launch(&launch("claude-code", "1"));
    Fx {
        statuses,
        scheduler,
        calls,
        runs,
    }
}

impl Fx {
    fn output(&self, text: &str) {
        self.statuses.on_output("T-1", "1", text.as_bytes());
    }

    fn hook(&self, signal: Signal) {
        self.statuses.note_hook("T-1", "1", signal);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

#[test]
fn an_idle_report_that_no_hook_follows_ends_the_turn_once() {
    let f = fixture();
    f.hook(Signal::Prompt);
    f.output(WORKING);
    f.hook(Signal::Activity);
    f.output(IDLE);

    f.scheduler.advance(IDLE_QUIET_MS - 1);
    // Said again: it counts from the first time.
    f.output(IDLE);
    assert!(f.calls().is_empty());
    f.scheduler.advance(1);
    assert_eq!(f.calls(), ["idle T-1/1"]);

    f.scheduler.advance(10 * IDLE_QUIET_MS);
    assert_eq!(f.calls(), ["idle T-1/1"]);
}

#[test]
fn a_hook_or_another_state_after_the_report_wins() {
    for signal in [
        Signal::Prompt,
        Signal::Activity,
        Signal::Asking,
        Signal::TurnEnded,
        Signal::TurnPaused,
        Signal::TurnAsked,
        Signal::Failed,
    ] {
        let f = fixture();
        f.hook(Signal::Prompt);
        f.output(IDLE);
        f.hook(signal);
        f.scheduler.advance(10 * IDLE_QUIET_MS);
        assert!(f.calls().is_empty(), "{signal:?}");
    }

    let f = fixture();
    f.hook(Signal::Prompt);
    f.output(IDLE);
    f.output(WORKING);
    f.scheduler.advance(10 * IDLE_QUIET_MS);
    assert!(f.calls().is_empty());
}

#[test]
fn the_time_of_an_old_report_does_not_end_the_wait_of_a_new_one() {
    let f = fixture();
    f.hook(Signal::Prompt);
    f.output(IDLE);
    f.scheduler.advance(IDLE_QUIET_MS - 1);
    f.output(WORKING);
    f.output(IDLE);
    f.scheduler.advance(1);
    assert!(f.calls().is_empty());
    f.scheduler.advance(IDLE_QUIET_MS);
    assert_eq!(f.calls(), ["idle T-1/1"]);
}

/// A turn that ended with background work left keeps its lane running, and Claude is idle.
#[test]
fn a_report_outside_a_turn_says_nothing_new() {
    let f = fixture();
    f.output(IDLE);
    f.hook(Signal::Prompt);
    f.hook(Signal::TurnPaused);
    f.output(IDLE);
    f.scheduler.advance(10 * IDLE_QUIET_MS);
    assert!(f.calls().is_empty());
}

#[test]
fn nothing_ends_when_the_agent_is_gone() {
    let f = fixture();
    f.hook(Signal::Prompt);
    *f.runs.lock().unwrap() = false;
    f.output(IDLE);
    f.scheduler.advance(IDLE_QUIET_MS);
    assert!(f.calls().is_empty());

    *f.runs.lock().unwrap() = true;
    f.output(WORKING);
    f.output(IDLE);
    f.statuses.forget("T-1", "1");
    f.scheduler.advance(IDLE_QUIET_MS);
    assert!(f.calls().is_empty());
}

#[test]
fn claude_code_gets_one_answer_for_each_start() {
    let f = fixture();
    f.output("\x1b[?u\x1b]7501");
    assert!(f.calls().is_empty());
    f.output(";?\x07\x1b[c");
    f.output(ASKS);
    assert_eq!(f.calls(), ["answer T-1/1"]);

    f.statuses.note_launch(&launch("claude-code", "1"));
    f.output(ASKS);
    assert_eq!(f.calls(), ["answer T-1/1", "answer T-1/1"]);
}

#[test]
fn only_a_terminal_where_natamux_started_claude_code_is_read() {
    let f = fixture();
    f.statuses.note_launch(&launch("codex", "2"));
    for terminal in ["2", "3"] {
        f.statuses.note_hook("T-1", terminal, Signal::Prompt);
        for text in [ASKS, IDLE] {
            f.statuses.on_output("T-1", terminal, text.as_bytes());
        }
    }
    // Another agent took the terminal of Claude Code.
    f.statuses.note_launch(&launch("codex", "1"));
    f.hook(Signal::Prompt);
    f.output(ASKS);
    f.output(IDLE);
    f.scheduler.advance(IDLE_QUIET_MS);
    assert!(f.calls().is_empty());
}
