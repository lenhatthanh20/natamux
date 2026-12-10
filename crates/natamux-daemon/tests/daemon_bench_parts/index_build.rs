//! The echo of a typed shell while the code index builds in the same process (T-0434,
//! acceptance 11: under 50 ms). Logged, not asserted, like the other index numbers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use natamux_daemon::shared::jobs::{Jobs, system_clock};
use natamux_daemon::terminals::service::AttachOptions;
use natamux_daemon::terminals::types::ClientRef;
use natamux_daemon::workspaces::symbols::queue::RepoIndex;
use natamux_daemon::workspaces::symbols::worktree::WorktreeIndex;
use natamux_git::test_support::{run_git, test_repo};

use super::{Echoes, Sink, TASK, emit, ms, setup, size};

/// Most typed keys; the build usually ends first.
const MAX_ECHOES: usize = 3_000;

fn php_file(n: usize) -> String {
    let mut text = format!("<?php\nclass C{n} extends Base\n{{\n");
    for m in 0..28 {
        text.push_str(&format!(
            "    public function method{m}(int $a, string $b): int\n    {{\n        return $a + {m};\n    }}\n\n"
        ));
    }
    text.push_str("}\n");
    text
}

/// A repo of PHP files, as many as `NATAMUX_BIG_FILES` says (default 20 000).
fn generate(files: usize) -> (natamux_git::test_support::TempDir, std::path::PathBuf) {
    let (root, dir) = test_repo();
    for n in 0..files {
        let file = dir.join(format!("php/d{}/C{n}.php", n % 50));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, php_file(n)).unwrap();
    }
    run_git(&dir, &["add", "--all"]);
    run_git(&dir, &["commit", "-m", "work"]);
    (root, dir)
}

/// Prints `index_build_echo_*` lines: p50, p95 and max of the echo while the first build runs.
pub fn echo_during_index_build() {
    let files: usize = std::env::var("NATAMUX_BIG_FILES")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(20_000);
    let (_root, dir) = generate(files);
    let (service, sinks) = setup();
    let (heard, arrivals) = channel();
    let typed = Arc::new(Echoes {
        live: AtomicBool::new(false),
        heard: Mutex::new(heard),
    });
    let client: ClientRef = typed.clone();
    let _detach = service
        .attach(TASK, client, size(), "typed", AttachOptions::default())
        .unwrap();
    let sink: Sink = Arc::clone(&sinks.lock().unwrap()[0]);

    let done = Arc::new(AtomicBool::new(false));
    let finished = Arc::clone(&done);
    let build = std::thread::spawn(move || {
        let started = Instant::now();
        let repo = RepoIndex::new("bench", None);
        let worktree = WorktreeIndex::new(dir, &repo);
        let jobs = Arc::new(Jobs::new(None, system_clock()));
        worktree.ensure_fresh(&jobs, None).unwrap();
        finished.store(true, Ordering::SeqCst);
        started.elapsed()
    });

    let mut delays = Vec::new();
    while !done.load(Ordering::SeqCst) && delays.len() < MAX_ECHOES {
        let start = Instant::now();
        emit(&sink, b"k");
        match arrivals.recv_timeout(Duration::from_secs(1)) {
            Ok(at) => delays.push(ms(at.duration_since(start))),
            Err(_) => delays.push(1000.0),
        }
        std::thread::sleep(Duration::from_millis(15));
        while arrivals.try_recv().is_ok() {}
    }
    let built = build.join().unwrap();
    service.close_all();
    delays.sort_by(f64::total_cmp);
    let at = |share: f64| {
        let last = delays.len().saturating_sub(1);
        let index = (last as f64 * share).round() as usize;
        delays.get(index).copied().unwrap_or(0.0)
    };
    println!("index_build_echo_files={files}");
    println!("index_build_echo_build_ms={}", ms(built));
    println!("index_build_echo_count={}", delays.len());
    println!("index_build_echo_p50_ms={}", at(0.5));
    println!("index_build_echo_p95_ms={}", at(0.95));
    println!("index_build_echo_max_ms={}", at(1.0));
    println!("index_build_echo_target_ms=50");
}
