//! The daemon numbers, run only with `NATAMUX_BENCH=1` (the daemon-bench CI job, release build):
//! idle and busy memory, echo delays (T-0210), snapshots and `serialize`, the task load and hooks
//! at once, also on the daemon's own wiring (`daemon_bench_parts/`). The table goes to the job
//! summary before the targets are checked, and the numbers as JSON to `scripts/perf-check.py`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
// The `json!` of the results has about 40 entries, three expansions each.
#![recursion_limit = "256"]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::terminals::limits::MAX_SESSIONS;
use natamux_daemon::terminals::service::{AttachOptions, TerminalOptions, TerminalService};
use natamux_daemon::terminals::types::{ClientRef, Frame, Size, TerminalClient};
use natamux_proto::terminals::messages::ServerMessage;
use natamux_pty::{Pty, PtyEvents, Signal, SpawnOptions};
use natamux_screen::Screen;

const TASK: &str = "T-0001";
const COLS: u16 = 120;
const ROWS: u16 = 40;
const IDLE_SHELLS: usize = 30;
const FLOODING: usize = 5;
const ECHOES: usize = 1_000;
/// Spec 7.3: a quiet shell echoes within this while others flood.
const ECHO_P95_MS: f64 = 10.0;
/// T-0210: 30 agents at work, one of them typed in.
const AGENTS: usize = 29;
const AGENT_ECHO_P95_MS: f64 = 5.0;
const PROMPT: &str = "\x1b[1mbench\x1b[0m ~/work % ";

/// Counts the allocations of the whole test binary, for the `serialize` case.
struct Counting;

static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);
static ALLOCATED: AtomicU64 = AtomicU64::new(0);

// SAFETY: every call goes to the system allocator with the same arguments.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED.fetch_add(layout.size() as u64, Ordering::Relaxed);
        // SAFETY: the caller keeps the contract of `GlobalAlloc::alloc`.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` came from this allocator, which is the system one.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        ALLOCATED.fetch_add(new_size as u64, Ordering::Relaxed);
        // SAFETY: as for `dealloc`, and the caller keeps the contract of `realloc`.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[path = "daemon_bench_parts/agent_echoes.rs"]
mod agent_echoes;
#[path = "daemon_bench_parts/big_repo.rs"]
mod big_repo;
#[path = "daemon_bench_parts/create_workers.rs"]
mod create_workers;
#[path = "daemon_bench_parts/folder_scan.rs"]
mod folder_scan;
#[path = "daemon_bench_parts/history_usage.rs"]
mod history_usage;
#[path = "daemon_bench_parts/index_build.rs"]
mod index_build;
#[path = "daemon_bench_parts/loads.rs"]
mod loads;
#[path = "daemon_bench_parts/new_rows.rs"]
mod new_rows;
#[path = "daemon_bench_parts/opens.rs"]
mod opens;
#[path = "daemon_bench_parts/shells_echo.rs"]
mod shells_echo;
#[path = "daemon_bench_parts/shells_scale.rs"]
mod shells_scale;
#[path = "daemon_bench_parts/snapshots.rs"]
mod snapshots;
#[path = "daemon_bench_parts/staged_hooks.rs"]
mod staged_hooks;

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// The numbers of a group of rows, by name.
type Rows = serde_json::Map<String, serde_json::Value>;

/// The output side of each fake pty, in the order the shells opened.
type Sinks = Arc<Mutex<Vec<Sink>>>;
type Sink = Arc<Mutex<Option<Box<dyn FnMut(Vec<u8>) + Send>>>>;

struct BenchPty(Sink);

impl Pty for BenchPty {
    fn start(&mut self, events: PtyEvents) {
        *self.0.lock().unwrap() = Some(events.on_data);
    }
    fn write(&mut self, _data: &[u8]) {}
    fn resize(&mut self, _cols: u16, _rows: u16) {}
    fn pause(&mut self) {}
    fn resume(&mut self) {}
    fn kill(&mut self, _signal: Signal) {}
}

fn setup() -> (TerminalService, Sinks) {
    let sinks: Sinks = Arc::default();
    let shared = Arc::clone(&sinks);
    let spawn = move |_: SpawnOptions| -> std::io::Result<Box<dyn Pty>> {
        let sink: Sink = Arc::default();
        shared.lock().unwrap().push(Arc::clone(&sink));
        Ok(Box::new(BenchPty(sink)))
    };
    let service = TerminalService::new(TerminalOptions {
        spawn: Arc::new(spawn),
        workspace_of: Arc::new(|task| Ok(format!("/work/{task}").into())),
        env: [("PATH".to_string(), "/bin".to_string())]
            .into_iter()
            .collect(),
        scheduler: Scheduler::real(),
        on_output: None,
        is_ended: None,
        bus: None,
        on_output_idle: None,
        on_exit: None,
        trace_input: false,
        screens_in: None,
    });
    (service, sinks)
}

fn emit(sink: &Sink, bytes: &[u8]) {
    if let Some(on_data) = sink.lock().unwrap().as_mut() {
        on_data(bytes.to_vec());
    }
}

/// A client that drops what it gets: the shell stays open after it leaves.
struct Nobody;

impl TerminalClient for Nobody {
    fn send(&self, _frame: Frame) {}
}

/// Tells when output comes once the catch-up ended.
struct Echoes {
    live: AtomicBool,
    heard: Mutex<Sender<Instant>>,
}

impl TerminalClient for Echoes {
    fn send(&self, frame: Frame) {
        match frame {
            Frame::Message(ServerMessage::Replayed { .. }) => {
                self.live.store(true, Ordering::SeqCst);
            }
            Frame::Bytes(_) if self.live.load(Ordering::SeqCst) => {
                self.heard.lock().unwrap().send(Instant::now()).ok();
            }
            _ => {}
        }
    }
}

fn size() -> Size {
    Size {
        cols: COLS,
        rows: ROWS,
    }
}

/// Opens shell `terminal` with a client that leaves at once.
fn open(service: &TerminalService, terminal: &str) {
    let client: ClientRef = Arc::new(Nobody);
    let options = AttachOptions::default();
    service
        .attach(TASK, client, size(), terminal, options)
        .unwrap()
        .detach();
}

/// A group of rows that panics gives no rows, and the others still run. A missing row fails
/// `scripts/perf-check.py`, so nothing is hidden.
fn guarded(name: &str, rows: impl FnOnce() -> Rows) -> Rows {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(rows)).unwrap_or_else(|_| {
        eprintln!("daemon bench: the rows of {name} failed");
        Rows::new()
    })
}

fn rss_kib() -> Option<u64> {
    let pid = std::process::id().to_string();
    let out = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &pid])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

/// In ms with 3 decimals, from the ns of the clock.
fn ms(duration: Duration) -> f64 {
    (duration.as_nanos() as f64 / 1_000.0).round() / 1_000.0
}

fn history() -> Vec<u8> {
    let lines = natamux_proto::terminals::history::scrollback_lines(COLS) + usize::from(ROWS);
    let mut text = String::new();
    for index in 0..lines {
        let head = format!("\x1b[3{}m{index:06}\x1b[0m ", index % 8);
        text += &head;
        text += &"x".repeat(usize::from(COLS) - 12);
        text += "\r\n";
    }
    text.into_bytes()
}

/// RSS of the daemon with 30 idle shells, against none.
fn idle_shells() -> (f64, f64) {
    let (service, sinks) = setup();
    let before = rss_kib().unwrap_or(0);
    let shells = IDLE_SHELLS.min(MAX_SESSIONS);
    for index in 1..=shells {
        open(&service, &index.to_string());
    }
    for sink in sinks.lock().unwrap().iter() {
        emit(sink, PROMPT.as_bytes());
    }
    std::thread::sleep(Duration::from_millis(200));
    let after = rss_kib().unwrap_or(0);
    service.close_all();
    let grown = after.saturating_sub(before) as f64;
    (
        (after as f64 / 1024.0 * 10.0).round() / 10.0,
        (grown / shells as f64).round(),
    )
}

/// The echo delay of a quiet shell while 5 others flood: p50 and p95 in ms.
fn echo_while_flooding() -> (f64, f64) {
    let (service, sinks) = setup();
    for index in 1..=FLOODING {
        open(&service, &format!("flood-{index}"));
    }
    let (heard, arrivals) = channel();
    let quiet = Arc::new(Echoes {
        live: AtomicBool::new(false),
        heard: Mutex::new(heard),
    });
    let client: ClientRef = quiet.clone();
    let _detach = service
        .attach(TASK, client, size(), "quiet", AttachOptions::default())
        .unwrap();
    let all: Vec<Sink> = sinks.lock().unwrap().clone();
    let stop = Arc::new(AtomicBool::new(false));
    let block: Vec<u8> = (0..600)
        .flat_map(|line| format!("{line:05} {}\r\n", "f".repeat(100)).into_bytes())
        .take(64 * 1024)
        .collect();
    let floods: Vec<_> = all[..FLOODING]
        .iter()
        .map(|sink| {
            let (sink, stop, block) = (Arc::clone(sink), Arc::clone(&stop), block.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    emit(&sink, &block);
                }
            })
        })
        .collect();
    let measured = echoes(&service, "quiet", &all[FLOODING], &arrivals);
    stop.store(true, Ordering::SeqCst);
    for flood in floods {
        flood.join().unwrap();
    }
    service.close_all();
    measured
}

/// Types into the shell of `sink` while the others print: p50 and p95 of the echo in ms. The key
/// goes in through `service.input`, as a real one, then the shell answers.
fn echoes(
    service: &TerminalService,
    terminal: &str,
    sink: &Sink,
    arrivals: &Receiver<Instant>,
) -> (f64, f64) {
    std::thread::sleep(Duration::from_millis(300));
    while arrivals.try_recv().is_ok() {}
    let mut delays = Vec::with_capacity(ECHOES);
    for _ in 0..ECHOES {
        let start = Instant::now();
        service.input(TASK, terminal, None, "k");
        emit(sink, b"k");
        if let Ok(at) = arrivals.recv_timeout(Duration::from_secs(1)) {
            delays.push(ms(at.duration_since(start)));
        } else {
            delays.push(1000.0);
        }
        std::thread::sleep(Duration::from_millis(15));
        while arrivals.try_recv().is_ok() {}
    }
    delays.sort_by(f64::total_cmp);
    let at = |share: f64| delays[((delays.len() - 1) as f64 * share).round() as usize];
    (at(0.5), at(0.95))
}

/// `serialize` of a full history on its own: ms, allocations and MiB allocated.
fn serialize() -> (f64, u64, f64) {
    let mut screen = Screen::new(COLS, ROWS);
    screen.write(&history());
    let (count, bytes) = (
        ALLOCATIONS.load(Ordering::SeqCst),
        ALLOCATED.load(Ordering::SeqCst),
    );
    let start = Instant::now();
    let snapshot = screen.snapshot();
    let took = start.elapsed();
    let count = ALLOCATIONS.load(Ordering::SeqCst) - count;
    let bytes = ALLOCATED.load(Ordering::SeqCst) - bytes;
    assert!(!snapshot.is_empty());
    let mib = (bytes as f64 / 1024.0 / 1024.0 * 10.0).round() / 10.0;
    (ms(took), count, mib)
}

#[test]
fn daemon_benchmark() {
    if std::env::var("NATAMUX_BENCH").as_deref() != Ok("1") {
        eprintln!("daemon bench: skipped, set NATAMUX_BENCH=1 to run it");
        return;
    }
    // First, while no other thread allocates.
    let (serialize_ms, allocations, allocated) = serialize();
    // The idle shells come first: memory the busy shells freed stays in the process RSS.
    let (rss_mib, per_shell_kib) = idle_shells();
    // Before the other benches, for the same reason. The growth is the number to read.
    let (busy_mib, busy_grown_mib, busy_shell_mib) = loads::busy_shells();
    let (echo_p50, echo_p95) = echo_while_flooding();
    let (agent_p50, agent_p95) = agent_echoes::echo_while_agents_print();
    let echo_split_p95 = agent_echoes::echo_split_while_flooding();
    let mut extra = Rows::new();
    extra.extend(guarded("index_echo", index_build::echo_during_index_build));
    let snapshot_ms = snapshots::full_history_snapshot();
    let opens = opens::measure();
    let ((full_kib, full_ms), (tail_kib, tail_ms)) = snapshots::catch_up();
    let (init_500, init_500_warm) = loads::task_init(500);
    let (init_2000, init_2000_warm) = loads::task_init(2_000);
    let at_once = loads::hooks_at_once(loads::AGENTS_AT_ONCE);
    let single = loads::hooks_single(loads::AGENTS_AT_ONCE);
    let paced = loads::hooks_paced(loads::AGENTS_AT_ONCE);
    let (staged_single, staged_paced) = staged_hooks::staged_hooks(loads::AGENTS_AT_ONCE);
    let folder_stall = folder_scan::hook_folder_scan_stall_max();
    let changes_list = folder_scan::changes_list_p50();
    // The rows of the owner's scale (T-0438). They come last: they leave memory and files behind.
    extra.extend(guarded("shells_scale", shells_scale::rows));
    extra.extend(guarded("task_store", loads::scale_rows));
    extra.extend(guarded("staged_50", staged_hooks::scale_rows));
    extra.extend(guarded("new_rows", new_rows::rows));
    extra.extend(big_repo::rows());
    extra.extend(guarded("index_rows", index_build::rows));
    let (busy, agents) = (loads::BUSY_SHELLS, loads::AGENTS_AT_ONCE);
    let table = format!(
        "| measure | value |\n|---|---|\n\
         | RSS with {IDLE_SHELLS} idle shells | {rss_mib} MiB ({per_shell_kib} KiB a shell) |\n\
         | echo of a quiet shell while {FLOODING} flood, p50 | {echo_p50} ms |\n\
         | echo of a quiet shell while {FLOODING} flood, p95 (target {ECHO_P95_MS}) | {echo_p95} ms |\n\
         | echo of a typed shell while {AGENTS} agents print, p50 | {agent_p50} ms |\n\
         | echo of a typed shell while {AGENTS} agents print, p95 (target {AGENT_ECHO_P95_MS}) | {agent_p95} ms |\n\
         | snapshot of a full history at {COLS} cols | {snapshot_ms} ms |\n\
         | serialize of a full history | {serialize_ms} ms, {allocations} allocations, {allocated} MiB |\n\
         | restored screen, attach to first snapshot, p50 (max 50) | {} ms |\n\
         | save of 30 screens at shutdown | {} ms |\n\
         | first output of a new login shell, p50 | {} |\n\
         | snapshot at 80 cols, full / catch-up | {full_kib} / {tail_kib} KiB, {full_ms} / {tail_ms} ms |\n\
         | RSS after {busy} shells printed 20 MB each | {busy_mib} MiB (grew {busy_grown_mib}, {busy_shell_mib} a shell) |\n\
         | `TaskSync::init`, 500 / 2,000 tasks, cold / warm | {init_500} / {init_500_warm}, {init_2000} / {init_2000_warm} ms |\n\
         | hook with {agents} agents at once, p50 / p95 | {} / {} ms |\n\
         | hook from one thread, p50 / p95 | {} / {} ms |\n\
         | hook from one thread, max, over 50 ms | {} ms, {} |\n\
         | hook with {agents} agents, 20 ms between hooks, p50 / p95 | {} / {} ms |\n\
         | hook with {agents} agents, 20 ms between hooks, max, over 50 ms | {} ms, {} |\n\
         | staged hook (stage runner, bus, sessions, usage), one thread p50 | {} ms |\n\
         | staged hook, {agents} agents, 20 ms between hooks, p95 / max | {} / {} ms |\n\
         | slowest hook, 2,000 task files, 20 ms between hooks | {folder_stall} ms |\n\
         | `list_changes` with counts, 20,000 files, 300 edited, 300 new, p50 | {changes_list} ms |\n\
         | echo of a shell with two writes 1 ms apart while {FLOODING} flood, p95 | {echo_split_p95} ms |\n",
        opens.restore_ms,
        opens.save_ms,
        opens.first_output_text(),
        at_once.p50,
        at_once.p95,
        single.p50,
        single.p95,
        single.max,
        single.over_50,
        paced.p50,
        paced.p95,
        paced.max,
        paced.over_50,
        staged_single.p50,
        staged_paced.p95,
        staged_paced.max,
    );
    let mut table = table;
    for (name, value) in &extra {
        table += &format!("| `{name}` | {value} |\n");
    }
    let mut numbers = serde_json::json!({
        "daemon_idle_rss_mb": rss_mib,
        "daemon_idle_30_shells_rss_mb": rss_mib,
        "daemon_idle_shell_kib": per_shell_kib,
        "echo_flood_p95_ms": echo_p95,
        "echo_agents_p95_ms": agent_p95,
        "snapshot_full_ms": snapshot_ms,
        "serialize_full_ms": serialize_ms,
        "snapshot_80_full_kib": full_kib,
        "snapshot_80_catch_up_kib": tail_kib,
        "serialize_80_full_ms": full_ms,
        "serialize_80_catch_up_ms": tail_ms,
        "daemon_busy_rss_mb": busy_mib,
        "daemon_busy_grown_mb": busy_grown_mib,
        "daemon_busy_shell_mb": busy_shell_mib,
        "task_init_500_ms": init_500,
        "task_init_500_warm_ms": init_500_warm,
        "task_init_2000_ms": init_2000,
        "task_init_2000_warm_ms": init_2000_warm,
        "hook_p50_ms": at_once.p50,
        "hook_p95_ms": at_once.p95,
        "hook_single_p50_ms": single.p50,
        "hook_single_p95_ms": single.p95,
        "hook_single_max_ms": single.max,
        "hook_single_over_50": single.over_50,
        "hook_paced_p50_ms": paced.p50,
        "hook_paced_p95_ms": paced.p95,
        "hook_paced_max_ms": paced.max,
        "hook_paced_over_50": paced.over_50,
        "hook_staged_single_p50_ms": staged_single.p50,
        "hook_staged_paced_p95_ms": staged_paced.p95,
        "hook_staged_paced_max_ms": staged_paced.max,
        "hook_folder_scan_stall_max_ms": folder_stall,
        "changes_list_ms": changes_list,
        "echo_split_p95_ms": echo_split_p95,
        "restore_snapshot_ms": opens.restore_ms,
        "screen_save_30_ms": opens.save_ms,
        "shell_first_output_ms": opens.first_output_ms,
    });
    if let Some(object) = numbers.as_object_mut() {
        object.extend(extra);
    }
    println!("daemon_bench: {numbers}");
    if let Ok(path) = std::env::var("NATAMUX_BENCH_JSON") {
        std::fs::write(&path, numbers.to_string()).unwrap();
    }
    println!("{table}");
    if let Ok(path) = std::env::var("GITHUB_STEP_SUMMARY") {
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        std::fs::write(&path, format!("{old}### Daemon bench\n\n{table}\n")).ok();
    }
    assert!(
        echo_p95 <= ECHO_P95_MS,
        "echo p95 {echo_p95} ms is over {ECHO_P95_MS} ms"
    );
    assert!(
        agent_p95 <= AGENT_ECHO_P95_MS,
        "echo p95 with {AGENTS} agents {agent_p95} ms is over {AGENT_ECHO_P95_MS} ms"
    );
}

#[test]
fn a_group_that_panics_gives_no_rows_and_times_have_3_decimals() {
    let rows = guarded("test", || panic!("a group failed"));
    assert!(rows.is_empty());
    assert_eq!(ms(Duration::from_nanos(1_234_567)), 1.235);
}
