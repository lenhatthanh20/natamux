//! A1 (T-0438): the terminal rows at the owner's scale, 100 to 300 shells. Real shells where the
//! row says open, spawn or close; fake ptys for the rest. A size is cut to `MAX_SESSIONS`, so the
//! same bench reaches 300 once the limit is raised. The size used goes to stderr and to the JSON
//! as `shells_used_*`; `NATAMUX_BENCH_SHELLS` lowers the 300.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::terminals::limits::{MAX_SESSIONS, MAX_SESSIONS_PER_TASK};
use natamux_daemon::terminals::service::{AttachOptions, TerminalOptions, TerminalService};
use natamux_daemon::terminals::types::ClientRef;
use serde_json::{Map, Value, json};

use super::shells_echo::{
    echo_attach_burst, echo_flood, reattach_idle, timer_latency, unwatched_cpu,
};
use super::{COLS, Nobody, Sink, emit, ms, rss_kib, setup, size};

pub(super) type Rows = Map<String, Value>;

fn env_number(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(default)
}

/// `wanted` shells, cut to the lowest of the bench size and the daemon's limit.
fn used(row: &str, wanted: usize) -> usize {
    let count = wanted
        .min(env_number("NATAMUX_BENCH_SHELLS", 300))
        .min(MAX_SESSIONS);
    eprintln!("daemon bench: {row} runs {count} shells (wanted {wanted}, limit {MAX_SESSIONS})");
    count
}

pub(super) fn r1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn mib(kib: u64) -> f64 {
    r1(kib as f64 / 1024.0)
}

/// The task and the terminal of shell `index`: a task never goes over its own limit.
pub(super) fn place(index: usize) -> (String, String) {
    let per = MAX_SESSIONS_PER_TASK;
    (
        format!("T-{:04}", index / per + 1),
        (index % per + 1).to_string(),
    )
}

pub(super) fn open_nobody(service: &TerminalService, index: usize) {
    let (task, terminal) = place(index);
    let client: ClientRef = Arc::new(Nobody);
    let options = AttachOptions::default();
    service
        .attach(&task, client, size(), &terminal, options)
        .unwrap()
        .detach();
}

/// `count` fake shells with no client, and their output sides in the order they opened.
pub(super) fn fake_shells(count: usize) -> (TerminalService, Vec<Sink>) {
    let (service, sinks) = setup();
    for index in 0..count {
        open_nobody(&service, index);
    }
    let all = sinks.lock().unwrap().clone();
    (service, all)
}

pub(super) fn settle_all(service: &TerminalService, count: usize) {
    for index in 0..count {
        let (task, terminal) = place(index);
        service.settled(&task, &terminal);
    }
}

pub(super) fn percentile(values: &mut [f64], share: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * share).round() as usize]
}

/// Open descriptors of this process, minus the one that reads the list.
fn open_fds() -> u64 {
    let list = std::fs::read_dir("/dev/fd");
    list.map_or(0, |list| list.count() as u64).saturating_sub(1)
}

/// CPU seconds of this process: user and system time.
pub(super) fn cpu_seconds() -> f64 {
    if let Ok(stat) = std::fs::read_to_string("/proc/self/stat")
        && let Some((_, rest)) = stat.rsplit_once(')')
    {
        let fields: Vec<&str> = rest.split_whitespace().collect();
        let ticks = |at: usize| {
            let text = fields.get(at);
            text.and_then(|text| text.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        return (ticks(11) + ticks(12)) / 100.0;
    }
    let pid = std::process::id().to_string();
    let out = std::process::Command::new("ps")
        .args(["-o", "time=", "-p", &pid])
        .output()
        .ok();
    let text = out.map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
    // `M:SS.cc` on macOS, `HH:MM:SS` on Linux.
    text.unwrap_or_default()
        .split(':')
        .filter_map(|part| part.parse::<f64>().ok())
        .fold(0.0, |total, part| total * 60.0 + part)
}

fn real_service(dir: &Path) -> TerminalService {
    let mut env: natamux_pty::Env = std::env::vars().collect();
    // A plain login shell: the row is about the daemon, not about a user's profile.
    env.insert("SHELL".into(), "/bin/sh".into());
    let cwd = dir.to_path_buf();
    TerminalService::new(TerminalOptions {
        spawn: Arc::new(natamux_pty::spawn_shell),
        workspace_of: Arc::new(move |_| Ok(cwd.clone())),
        env,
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

struct RealRun {
    open_ms: f64,
    spawn_p95_ms: f64,
    refused: usize,
    rss_mib: f64,
    fds: u64,
    close_ms: f64,
}

/// `count` real shells: open and type into each, look at memory and descriptors, close them all.
fn real_run(count: usize) -> RealRun {
    let dir = super::loads::temp_dir("real-shells");
    let service = real_service(&dir);
    let (mut spawn, mut refused) = (Vec::with_capacity(count), 0);
    let start = Instant::now();
    for index in 0..count {
        let (task, terminal) = place(index);
        let client: ClientRef = Arc::new(Nobody);
        let one = Instant::now();
        match service.attach(&task, client, size(), &terminal, AttachOptions::default()) {
            Ok(detach) => detach.detach(),
            Err(_) => {
                refused += 1;
                continue;
            }
        }
        spawn.push(ms(one.elapsed()));
        service.input(&task, &terminal, None, "echo natamux-bench\n");
    }
    let open_ms = ms(start.elapsed());
    std::thread::sleep(Duration::from_millis(500));
    let (rss, fds) = (rss_kib().unwrap_or(0), open_fds());
    let start = Instant::now();
    service.close_all();
    let close_ms = ms(start.elapsed());
    // The shells end after the call; the next run must not see them.
    std::thread::sleep(Duration::from_millis(500));
    std::fs::remove_dir_all(&dir).ok();
    RealRun {
        open_ms,
        spawn_p95_ms: percentile(&mut spawn, 0.95),
        refused,
        rss_mib: mib(rss),
        fds,
        close_ms,
    }
}

/// The RSS in MiB of `count` fake shells that each printed `NATAMUX_BENCH_BUSY_MB` MB.
fn busy_rss(count: usize) -> f64 {
    let (service, sinks) = fake_shells(count);
    let megabytes = env_number("NATAMUX_BENCH_BUSY_MB", 4);
    let line = format!("{}\r\n", "b".repeat(usize::from(COLS) - 2));
    let block = line.repeat(64 * 1024 / line.len()).into_bytes();
    let printers: Vec<_> = sinks
        .into_iter()
        .map(|sink| {
            let block = block.clone();
            std::thread::spawn(move || {
                for _ in 0..megabytes * 1024 * 1024 / block.len() {
                    emit(&sink, &block);
                }
            })
        })
        .collect();
    for printer in printers {
        printer.join().unwrap();
    }
    settle_all(&service, count);
    let rss = rss_kib().unwrap_or(0);
    service.close_all();
    mib(rss)
}

/// MB a second parsed by `count` shells at once, from a fixed total.
fn parse_scaling(count: usize) -> f64 {
    let (service, sinks) = fake_shells(count);
    let total = env_number("NATAMUX_BENCH_PARSE_MB", 96) * 1024 * 1024;
    let line = format!("{}\r\n", "p".repeat(usize::from(COLS) - 2));
    let block = line.repeat(64 * 1024 / line.len()).into_bytes();
    let rounds = (total / count / block.len()).max(1);
    let start = Instant::now();
    let printers: Vec<_> = sinks
        .into_iter()
        .map(|sink| {
            let block = block.clone();
            std::thread::spawn(move || {
                for _ in 0..rounds {
                    emit(&sink, &block);
                }
            })
        })
        .collect();
    for printer in printers {
        printer.join().unwrap();
    }
    settle_all(&service, count);
    let seconds = start.elapsed().as_secs_f64();
    service.close_all();
    r1((count * rounds * block.len()) as f64 / 1e6 / seconds)
}

/// MB a shell holds after it printed more than its output ring, with no client: the ring and
/// the screen history together (the ring alone cannot be read from outside).
fn ring_shell(count: usize) -> f64 {
    let (service, sinks) = fake_shells(count);
    let before = rss_kib().unwrap_or(0);
    let line = format!("{}\r\n", "r".repeat(usize::from(COLS) - 2));
    let block = line.repeat(500).into_bytes();
    let rounds = 3 * 1024 * 1024 / block.len() + 1;
    for sink in &sinks {
        for _ in 0..rounds {
            emit(sink, &block);
        }
    }
    settle_all(&service, count);
    let after = rss_kib().unwrap_or(0);
    service.close_all();
    (after.saturating_sub(before) as f64 / 1024.0 / count as f64 * 100.0).round() / 100.0
}

/// A real run of `wanted` shells (cut to the limit); the size used goes to the JSON.
fn real(rows: &mut Rows, name: &str, wanted: usize) -> RealRun {
    let count = used(name, wanted);
    rows.insert(format!("shells_used_{name}"), json!(count));
    real_run(count)
}

pub fn rows() -> Rows {
    let mut rows = Rows::new();
    let small = real(&mut rows, "close_64", 64);
    let hundred = real(&mut rows, "open_100", 100);
    let large = real(&mut rows, "open_300", 300);
    rows.insert("close_all_64_ms".into(), json!(small.close_ms));
    rows.insert("shells_open_100_ms".into(), json!(hundred.open_ms));
    rows.insert("shell_spawn_p95_ms".into(), json!(hundred.spawn_p95_ms));
    rows.insert("shells_open_300_ms".into(), json!(large.open_ms));
    rows.insert("shells_refused_300".into(), json!(large.refused));
    rows.insert("daemon_idle_300_rss_mb".into(), json!(large.rss_mib));
    rows.insert("daemon_fds_300".into(), json!(large.fds));
    rows.insert("close_all_300_ms".into(), json!(large.close_ms));
    let many = used("fake_300", 300);
    rows.insert("shells_used_fake_300".into(), json!(many));
    rows.insert("daemon_busy_300_rss_mb".into(), json!(busy_rss(many)));
    for wanted in [8, 64, 300] {
        let count = used(&format!("parse_{wanted}"), wanted);
        let speed = parse_scaling(count);
        rows.insert(format!("parse_scaling_{wanted}_mb_s"), json!(speed));
    }
    rows.insert(
        "timer_latency_300_p99_ms".into(),
        json!(timer_latency(many)),
    );
    rows.insert("echo_flood_300_p95_us".into(), json!(echo_flood(many)));
    rows.insert(
        "echo_while_attach_burst_p95_us".into(),
        json!(echo_attach_burst()),
    );
    let idle = used("reattach_100", 100);
    rows.insert("reattach_idle_100_ms".into(), json!(reattach_idle(idle)));
    rows.insert(
        "daemon_cpu_300_unwatched_pct".into(),
        json!(unwatched_cpu(many)),
    );
    rows.insert("daemon_ring_shell_mb".into(), json!(ring_shell(idle)));
    rows
}
