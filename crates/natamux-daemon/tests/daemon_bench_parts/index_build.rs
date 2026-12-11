//! The echo of a typed shell while the code index builds in the same process (T-0434,
//! acceptance 11: under 50 ms). Logged, not asserted, like the other index numbers.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use natamux_daemon::shared::jobs::{Jobs, system_clock};
use natamux_daemon::terminals::service::AttachOptions;
use natamux_daemon::terminals::types::ClientRef;
use natamux_daemon::workspaces::symbols::parse::Types;
use natamux_daemon::workspaces::symbols::queue::RepoIndex;
use natamux_daemon::workspaces::symbols::resolve::{definitions, search};
use natamux_daemon::workspaces::symbols::worktree::WorktreeIndex;
use natamux_git::test_support::{run_git, test_repo};
use natamux_proto::workspaces::symbols::DefinitionQuery;
use serde_json::json;

use super::{Echoes, Rows, Sink, TASK, emit, ms, rss_kib, setup, size};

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
pub fn echo_during_index_build() -> Rows {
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
        service.input(TASK, "typed", None, "k");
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
    let mut rows = Rows::new();
    rows.insert("index_build_echo_p95_us".into(), json!(at(0.95) * 1000.0));
    rows.insert("index_build_echo_build_ms".into(), json!(ms(built)));
    rows
}

/// What the rows of the index measure: files, extra worktrees.
fn env_number(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(default)
}

const TYPES: &str = "phpx:PHP";

/// A mix as the owner's repositories have: PHP (half of it custom extensions), JS, TS, templates.
fn generate_mixed(files: usize) -> (natamux_git::test_support::TempDir, std::path::PathBuf) {
    let (root, dir) = test_repo();
    let write = |path: String, text: &str| {
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    for n in 0..files {
        match n % 10 {
            0..=1 => write(format!("php/d{}/C{n}.phpx", n % 20), &php_class(n)),
            2..=3 => write(format!("php/d{}/L{n}.php", n % 20), &php_class(n)),
            4..=5 => write(
                format!("js/d{}/m{n}.js", n % 20),
                &format!("export function run{n}(a) {{\n  return a + {n};\n}}\n"),
            ),
            6..=7 => write(
                format!("ts/d{}/t{n}.ts", n % 20),
                &format!("export class T{n} {{\n  go(): number {{ return {n}; }}\n}}\n"),
            ),
            _ => write(format!("tpl/d{}/v{n}.tpl", n % 20), "<div></div>\n"),
        }
    }
    write(
        "php/Base.php".into(),
        "<?php\nclass Base { public function save() {} }\n",
    );
    run_git(&dir, &["add", "--all"]);
    run_git(&dir, &["commit", "-q", "-m", "work"]);
    (root, dir)
}

fn php_class(n: usize) -> String {
    let head = "<?php\nnamespace App\\N";
    let mut text = format!("{head}{};\nclass C{n} extends Base\n{{\n", n % 40);
    for m in 0..10 {
        text.push_str(&format!(
            "    public function method{m}(int $a): int\n    {{\n        return $a + {m};\n    }}\n"
        ));
    }
    text.push_str("}\n");
    text
}

fn p95_us(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[((times.len() - 1) as f64 * 0.95).round() as usize]
}

/// p95 in us of 200 Go to Definition and 200 Go to Symbol answers on the built main worktree.
fn query_rows(main: &WorktreeIndex, files: usize) -> Rows {
    let snapshot = main.snapshot();
    let types = Types::parse(TYPES);
    let found: Vec<f64> = (0..200)
        .map(|step| {
            let n = step * 37 % files.max(1);
            let query = DefinitionQuery {
                name: format!("method{}", step % 10),
                want: "method".into(),
                class: Some(format!("C{n}")),
                from: format!("php/d{}/C{n}.phpx", n % 20),
                types: TYPES.into(),
                ..DefinitionQuery::default()
            };
            let start = Instant::now();
            std::hint::black_box(definitions(&snapshot, &query, &types));
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    let words = ["method1", "mthd2", "C99", "Base", "go"];
    let searched: Vec<f64> = (0..200)
        .map(|step| {
            let start = Instant::now();
            std::hint::black_box(search(&snapshot, words[step % words.len()]));
            start.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    let mut rows = Rows::new();
    rows.insert(
        "index_definitions_p95_us".into(),
        json!(p95_us(found).round()),
    );
    rows.insert(
        "index_search_p95_us".into(),
        json!(p95_us(searched).round()),
    );
    rows
}

/// The rows of the code index on a generated repository (T-0438 A4): the first build, a refresh
/// with many worktrees, the open of the stored index, and the answers. `NATAMUX_BIG_FILES`
/// (100,000) and `NATAMUX_BIG_WORKTREES` (13, the main checkout included) set the size.
pub fn rows() -> Rows {
    let files = env_number("NATAMUX_BIG_FILES", 100_000);
    let worktrees = env_number("NATAMUX_BIG_WORKTREES", 13).max(1);
    let (root, dir) = generate_mixed(files);
    let store = root.path().join("big.jsonl");
    let repo = RepoIndex::new("big", Some(store.clone()));
    let jobs = Arc::new(Jobs::new(None, system_clock()));
    let main = WorktreeIndex::new(dir.clone(), &repo);
    let before = rss_kib().unwrap_or(0);
    let start = Instant::now();
    let built = main.ensure_fresh(&jobs, Some(TYPES));
    let mut rows = Rows::new();
    rows.insert("index_build_100k_ms".into(), json!(ms(start.elapsed())));
    rows.insert("index_build_100k_ok".into(), json!(built.is_ok()));
    rows.insert("index_files".into(), json!(files));
    if let Err(error) = built {
        eprintln!("daemon bench: the index build failed: {error}");
        return rows;
    }
    let grown = rss_kib().unwrap_or(0).saturating_sub(before);
    // RSS right after the build, as a peak: the build's memory is not given back yet.
    rows.insert("index_build_peak_rss_mb".into(), json!(grown / 1024));
    rows.extend(query_rows(&main, files));
    let mut extra = Vec::new();
    for n in 1..worktrees {
        let path = root.path().join(format!("wt{n}"));
        let branch = format!("b{n}");
        let args = [
            "worktree",
            "add",
            "-q",
            "-b",
            &branch,
            path.to_str().unwrap(),
        ];
        run_git(&dir, &args);
        let worktree = WorktreeIndex::new(path, &repo);
        if worktree.ensure_fresh(&jobs, Some(TYPES)).is_err() {
            eprintln!("daemon bench: the index of worktree {n} failed");
        }
        extra.push(worktree);
    }
    rows.insert("index_worktrees".into(), json!(worktrees));
    std::fs::write(dir.join("php/Base.php"), "<?php\nclass Base {}\n").unwrap();
    main.mark_stale();
    let start = Instant::now();
    let refreshed = main.ensure_fresh(&jobs, Some(TYPES));
    rows.insert(
        "index_refresh_13x100k_ms".into(),
        json!(ms(start.elapsed())),
    );
    rows.insert("index_refresh_ok".into(), json!(refreshed.is_ok()));
    drop((extra, main, repo));
    let start = Instant::now();
    let reopened = RepoIndex::new("big", Some(store.clone()));
    rows.insert("index_open_from_disk_ms".into(), json!(ms(start.elapsed())));
    let size = std::fs::metadata(&store).map_or(0, |meta| meta.len());
    rows.insert("index_store_mb".into(), json!(size / 1024 / 1024));
    drop(reopened);
    rows
}
