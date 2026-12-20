//! T-0502: Windows names no foreground program, so an agent a person starts in a terminal they
//! opened by hand counts only by the command lines under the shell.

use std::sync::{Arc, Mutex};

use natamux_agents::hooks::Signal;
use natamux_daemon::agents::idle_pause::{IdlePause, IdlePauseOptions, PausableShells};
use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::terminals::open_shells::{OpenShells, OpenShellsOptions};
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::actions::StageAction;
use serde_json::{Value, json};

use crate::context::act_to;
use crate::running_agent_prompt::windows_runner;
use crate::support::SIZE;
use crate::{Fixture, expect_submitted};

const CODEX: &str = r#""C:\Program Files\nodejs\node.exe" "C:\Users\me\AppData\Roaming\npm\node_modules\@openai\codex\bin\codex.js""#;
const OPENCODE: &str = r#""C:\Program Files\nodejs\node.exe" C:\Users\me\AppData\Roaming\npm\node_modules\opencode-ai\bin\opencode"#;

/// Terminal 2, opened by hand: no stage launched an agent in it.
fn hand_shell(f: &Fixture, lines: Option<&[&str]>) -> String {
    let task = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    f.with_workspace(&task.id);
    f.terminals.run(&task.id, "echo ready", "2", SIZE).unwrap();
    let pty = f.ptys().pop().unwrap();
    pty.set_program(None);
    pty.state().command_lines =
        lines.map(|lines| lines.iter().map(|line| line.to_string()).collect());
    task.id
}

fn windows() -> Fixture {
    let mut f = Fixture::new();
    windows_runner(&mut f);
    f
}

// Regression (T-0502): "No agent runs in this terminal" for Codex or OpenCode started by hand.
#[test]
fn on_windows_a_known_agent_under_a_hand_made_shell_runs() {
    for line in [CODEX, OPENCODE] {
        let f = windows();
        let pwsh = r#""C:\Program Files\PowerShell\7\pwsh.exe""#;
        let id = hand_shell(&f, Some(&[pwsh, line]));
        assert!(f.runner.run.agent_runs(&id, "2"), "{line}");
    }
}

#[test]
fn on_windows_a_plain_command_or_no_list_is_no_agent() {
    for lines in [
        Some(&[r#""C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo"#][..]),
        Some(&[r#""C:\Program Files\Git\cmd\git.exe" log"#][..]),
        Some(&[r#"\??\C:\Windows\system32\conhost.exe 0xffffffff -ForceV1"#][..]),
        Some(&[][..]),
        None,
    ] {
        let f = windows();
        let id = hand_shell(&f, lines);
        assert!(!f.runner.run.agent_runs(&id, "2"), "{lines:?}");
    }
}

// macOS and Linux keep their answer when the foreground read fails.
#[test]
fn elsewhere_an_unknown_foreground_with_no_launch_is_no_agent() {
    let f = Fixture::new();
    let id = hand_shell(&f, Some(&[CODEX]));
    assert!(!f.runner.run.agent_runs(&id, "2"));
}

/// Test-spec case 19: the idle pause of the daemon, on the runner's `agent_runs`. One minute of
/// the setting is 1 s of the manual clock; the project pauses after 30 minutes.
struct Idle {
    scheduler: Arc<Scheduler>,
    open: Arc<OpenShells>,
    idle: Arc<IdlePause>,
    paused: Arc<Mutex<Vec<Value>>>,
}

const MINUTE: u64 = 1_000;

fn idle_pause(f: &Fixture) -> Idle {
    let scheduler = Scheduler::manual();
    let open = OpenShells::new(OpenShellsOptions {
        data_dir: f.data_dir.clone(),
        terminals: Arc::new(f.terminals.clone()),
        bus: Arc::clone(&f.bus),
        scheduler: Arc::clone(&scheduler),
        is_ended: Arc::new(|_| false),
        agent_runs: None,
        agent_in: None,
        save: None,
    });
    open.start();
    let (tasks, runs) = (f.tasks.clone(), f.runner.clone());
    let paused: Arc<Mutex<Vec<Value>>> = Arc::default();
    let sink = Arc::clone(&paused);
    let idle = IdlePause::new(IdlePauseOptions {
        scheduler: Arc::clone(&scheduler),
        minute_ms: MINUTE,
        shells: Arc::new(f.terminals.clone()) as Arc<dyn PausableShells>,
        open_shells: Arc::clone(&open),
        task_of: Arc::new(move |id: &str| tasks.get_task(id).ok()),
        minutes_of: Arc::new(|_: &Task| Some(30)),
        agent_runs: Arc::new(move |task_id: &str, terminal: &str| {
            runs.run.agent_runs(task_id, terminal)
        }),
        on_paused: Arc::new(move |_: &str, _: &str, payload: Value| {
            sink.lock().unwrap().push(payload);
        }),
    });
    idle.start();
    Idle {
        scheduler,
        open,
        idle,
        paused,
    }
}

impl Idle {
    /// Codex in terminal 2 noted on session s-1, its turn ended `minutes` ago.
    fn idle_for(&self, f: &Fixture, id: &str, minutes: u64) {
        f.settle();
        self.open.note_session(id, "2", "codex", "s-1");
        self.idle.note_signal(id, "2", Signal::TurnEnded);
        self.scheduler.advance(minutes * MINUTE);
    }
}

#[test]
fn on_windows_the_idle_pause_pauses_an_agent_started_by_hand() {
    let f = windows();
    let idle = idle_pause(&f);
    let pwsh = r#""C:\Program Files\PowerShell\7\pwsh.exe""#;
    let id = hand_shell(&f, Some(&[pwsh, CODEX]));

    idle.idle_for(&f, &id, 30);

    assert_eq!(
        *idle.paused.lock().unwrap(),
        [json!({ "terminal": "2", "agent": "codex", "session": "s-1", "idleMinutes": 30 })]
    );
}

#[test]
fn on_windows_the_idle_pause_drops_a_shell_with_only_powershell_listed() {
    let f = windows();
    let idle = idle_pause(&f);
    let pwsh = r#""C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo"#;
    let id = hand_shell(&f, Some(&[pwsh]));

    idle.idle_for(&f, &id, 60);
    assert!(idle.paused.lock().unwrap().is_empty());

    // Dropped, not kept waiting: an agent listed later is no idle agent of that turn end.
    f.ptys().pop().unwrap().state().command_lines = Some(vec![pwsh.into(), CODEX.into()]);
    idle.scheduler.advance(60 * MINUTE);
    assert!(idle.paused.lock().unwrap().is_empty());
}

/// Terminal 1, opened by hand before the spec stage starts in it; `lines` run under its shell.
fn spec_in_hand_shell(f: &Fixture, lines: &[&str]) -> crate::FakePty {
    let task = f.created(json!({ "title": "Export tasks", "agent": "claude-code" }));
    // Held at the context gate, so the spec stage starts only when the shell is set up.
    f.apply(
        &task.id,
        json!({ "source": "human", "type": "state.overridden", "payload": { "to": "review", "stage": "context" } }),
    );
    f.with_workspace(&task.id);
    f.terminals.run(&task.id, "echo ready", "1", SIZE).unwrap();
    let pty = f.ptys().pop().unwrap();
    pty.set_program(None);
    pty.state().command_lines = Some(lines.iter().map(|line| line.to_string()).collect());
    act_to(f, &task.id, StageAction::Approve, None, None);
    let now = f.task(&task.id);
    assert_eq!(
        (now.stage.as_str(), now.state),
        ("spec", TaskState::Running)
    );
    pty
}

/// The window title the Windows launch line sets when its agent ends.
const LAUNCHED: &str = "natamux-agent-exited";

// Test-spec case 20 (a).
#[test]
fn on_windows_a_stage_pastes_its_prompt_into_an_agent_started_by_hand() {
    let f = windows();
    let pwsh = r#""C:\Program Files\PowerShell\7\pwsh.exe""#;
    let pty = spec_in_hand_shell(&f, &[pwsh, CODEX]);

    expect_submitted(&pty, "Task: Export tasks");
    assert!(!pty.written().concat().contains(LAUNCHED));
}

// Test-spec case 20 (b).
#[test]
fn on_windows_a_stage_launches_its_agent_where_only_powershell_runs() {
    let f = windows();
    let pwsh = r#""C:\Program Files\PowerShell\7\pwsh.exe" -NoLogo"#;
    let pty = spec_in_hand_shell(&f, &[pwsh]);

    let written = pty.written().concat();
    assert!(written.contains(LAUNCHED), "{written}");
    assert!(!written.contains("\x1b[200~"));
}
