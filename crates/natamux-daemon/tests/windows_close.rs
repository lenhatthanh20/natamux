//! T-0502 test-spec case 22: closing a hand-made shell on Windows. The pty now gives a table
//! reader, so the close takes the `kill_in` path; a kill is `taskkill /T` and must not wait for
//! a PowerShell read of the process table. Real ConPTY shell, real clock.

#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::terminals::limits::{EXIT_WAIT_MS, KILL_GRACE_MS};
use natamux_daemon::terminals::service::{AttachOptions, TerminalOptions, TerminalService};
use natamux_daemon::terminals::types::{ClientRef, Frame, Size, TerminalClient};
use natamux_pty::{ProcessTable, Pty, PtyEvents, Signal, SpawnOptions, TableReader};

const TASK: &str = "T-0001";
const WAIT: Duration = Duration::from_secs(30);
/// Far below a PowerShell start, which takes most of a second.
const NO_POWERSHELL: Duration = Duration::from_millis(200);

/// Each table read: whether it was fresh, and how long it took.
type Reads = Arc<Mutex<Vec<(bool, Duration)>>>;

/// The real Windows pty, with its table reads timed.
struct Timed {
    inner: Box<dyn Pty>,
    reads: Reads,
}

impl Pty for Timed {
    fn start(&mut self, events: PtyEvents) {
        self.inner.start(events);
    }
    fn write(&mut self, data: &[u8]) {
        self.inner.write(data);
    }
    fn resize(&mut self, cols: u16, rows: u16) {
        self.inner.resize(cols, rows);
    }
    fn pause(&mut self) {
        self.inner.pause();
    }
    fn resume(&mut self) {
        self.inner.resume();
    }
    fn kill(&mut self, signal: Signal) {
        self.inner.kill(signal);
    }
    fn leftover(&self) -> bool {
        self.inner.leftover()
    }
    fn foreground(&self) -> Option<String> {
        self.inner.foreground()
    }
    fn commands(&self) -> Option<Vec<String>> {
        self.inner.commands()
    }
    fn processes(&self) -> Option<TableReader> {
        let read = self.inner.processes()?;
        let reads = Arc::clone(&self.reads);
        Some(Arc::new(move |fresh| {
            let start = Instant::now();
            let table = read(fresh);
            reads.lock().unwrap().push((fresh, start.elapsed()));
            table
        }))
    }
    fn kill_in(&mut self, signal: Signal, table: &ProcessTable) {
        self.inner.kill_in(signal, table);
    }
    fn leftover_in(&self, table: &ProcessTable) -> bool {
        self.inner.leftover_in(table)
    }
    fn commands_in(&self, table: &ProcessTable) -> Option<Vec<String>> {
        self.inner.commands_in(table)
    }
}

struct Nobody;

impl TerminalClient for Nobody {
    fn send(&self, _frame: Frame) {}
}

fn service(dir: &Path, reads: &Reads) -> TerminalService {
    let reads = Arc::clone(reads);
    let spawn = move |options: SpawnOptions| -> std::io::Result<Box<dyn Pty>> {
        let inner = natamux_pty::spawn_shell(options)?;
        let reads = Arc::clone(&reads);
        Ok(Box::new(Timed { inner, reads }))
    };
    let cwd = dir.to_path_buf();
    TerminalService::new(TerminalOptions {
        spawn: Arc::new(spawn),
        workspace_of: Arc::new(move |_| Ok(cwd.clone())),
        env: std::env::vars().collect(),
        scheduler: Scheduler::real(),
        on_output: None,
        is_ended: None,
        bus: None,
        on_output_idle: None,
        on_exit: None,
        trace_input: false,
        screens_in: None,
    })
}

/// The pid a shell wrote to `file`, once it is there.
fn pid_in(file: &Path) -> u32 {
    let start = Instant::now();
    loop {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        if let Ok(pid) = text.trim().trim_start_matches('\u{feff}').parse() {
            return pid;
        }
        assert!(start.elapsed() < WAIT, "no pid in {}", file.display());
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn alive(pid: u32) -> bool {
    let out = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
}

#[test]
fn closing_a_hand_made_shell_ends_it_and_its_child_without_a_powershell_read() {
    let dir = std::env::temp_dir().join(format!("natamux-windows-close-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let reads: Reads = Arc::default();
    let service = service(&dir, &reads);
    let client: ClientRef = Arc::new(Nobody);
    service
        .attach(
            TASK,
            client,
            Size { cols: 80, rows: 24 },
            "1",
            AttachOptions::default(),
        )
        .unwrap()
        .detach();
    // Typed by hand: the shell notes its pid, then starts a child that notes its own and waits.
    service.input(TASK, "1", None, "$PID | Set-Content shell.pid\r");
    service.input(
        TASK,
        "1",
        None,
        "powershell.exe -NoProfile -Command '$PID | Set-Content child.pid; Start-Sleep 120'\r",
    );
    let shell = pid_in(&dir.join("shell.pid"));
    let child = pid_in(&dir.join("child.pid"));
    assert!(alive(shell) && alive(child));
    reads.lock().unwrap().clear();

    let start = Instant::now();
    service.close_one(TASK, "1");
    let limit = Duration::from_millis(KILL_GRACE_MS + EXIT_WAIT_MS);
    while (alive(shell) || alive(child)) && start.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(50));
    }

    assert!(!alive(shell), "shell {shell} still runs");
    assert!(!alive(child), "child {child} still runs");
    let reads = reads.lock().unwrap().clone();
    assert!(!reads.is_empty(), "the close read no table");
    for (fresh, took) in &reads {
        assert!(*fresh && *took < NO_POWERSHELL, "{reads:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
