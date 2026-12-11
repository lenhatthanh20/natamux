//! T-0438 A3, A4, A5, A6: the rows that need a big generated repository, run on the real
//! workspace service: a 100,000-file repository with a local bare origin (create, search, file
//! names, the changes of 20,000 files, delete), a burst of creates, 300 worktrees, 40 projects,
//! the history graph and the usage reader. Sizes: `NATAMUX_BENCH_TRACKED` (100,000) and
//! `NATAMUX_BENCH_CHANGED` (20,000). A row of a group that cannot run is missing, not wrong.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use natamux_daemon::projects::repos::Repos;
use natamux_daemon::shared::event_bus::EventBus;
use natamux_daemon::shared::jobs::{Clock, Jobs, system_clock};
use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::tasks::records::WorkspaceChange;
use natamux_daemon::tasks::service::{TaskService, TaskServiceOptions};
use natamux_daemon::workspaces::service::{WorkspaceOptions, WorkspaceService};
use natamux_git::changes::list_changes;
use natamux_git::exec::{git, spawn_count};
use natamux_git::test_support::{TempDir, bare_origin, run_git, test_repo};
use natamux_proto::workspaces::search::SearchQuery;
use natamux_store::task_index::TaskIndex;
use serde_json::{Map, Value, json};

pub(super) type Rows = Map<String, Value>;

pub(super) fn env_number(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(default)
}

/// In ms with 3 decimals.
pub(super) fn ms3(duration: Duration) -> f64 {
    (duration.as_nanos() as f64 / 1_000.0).round() / 1_000.0
}

pub(super) fn median(mut times: Vec<Duration>) -> f64 {
    times.sort();
    ms3(times[times.len() / 2])
}

/// A real repository with its task service and workspace service.
pub(super) struct Harness {
    root: TempDir,
    pub(super) repo: PathBuf,
    tasks: TaskService,
    pub(super) ws: Arc<WorkspaceService>,
    /// What the workspace service logged, such as the steps of a create.
    log: Arc<Mutex<Vec<String>>>,
}

impl Harness {
    pub(super) fn new(origin: bool) -> Harness {
        Harness::with_clock(origin, system_clock())
    }

    /// The workspace service reads `now`, so a bench can move time.
    fn with_clock(origin: bool, now: Clock) -> Harness {
        let (root, repo) = test_repo();
        if origin {
            bare_origin(root.path());
        }
        let data = root.path().join("data");
        fs::create_dir(&data).unwrap();
        let repos_file = json!([{ "id": "default", "name": "default", "path": repo }]);
        fs::write(data.join("repos.json"), repos_file.to_string()).unwrap();
        let tasks = TaskService::new(TaskServiceOptions {
            data_dir: data.clone(),
            index: TaskIndex::open(Path::new(":memory:")).unwrap(),
            bus: EventBus::new(),
            now: None,
            settings_of: None,
            clock: None,
        });
        let repos = Repos::new(&data, system_clock());
        let mut options = WorkspaceOptions::new(
            data,
            root.path().join("worktrees"),
            tasks.clone(),
            repos,
            EventBus::new(),
            Arc::new(Jobs::new(None, system_clock())),
            Scheduler::manual(),
        );
        options.run_gh = Arc::new(|_cwd: &Path, _args: &[String]| Ok(String::new()));
        options.now = now;
        let log: Arc<Mutex<Vec<String>>> = Arc::default();
        let lines = Arc::clone(&log);
        options.log = Arc::new(move |line| lines.lock().unwrap().push(line.to_string()));
        Harness {
            root,
            repo,
            tasks,
            ws: WorkspaceService::new(options),
            log,
        }
    }

    pub(super) fn task(&self, title: &str) -> String {
        let input = json!({ "title": title });
        self.tasks.create_task(Some(&input), &[], true).unwrap().id
    }

    /// The ms of a step in the last create line, "T-1 workspace: fetch 5 ms, checkout 9 ms, ok".
    fn step_ms(&self, name: &str) -> Option<i64> {
        let log = self.log.lock().unwrap();
        let line = log
            .iter()
            .rev()
            .find(|line| line.contains(" workspace: "))?;
        let after = line.split(&format!("{name} ")).nth(1)?;
        after.split(" ms").next()?.parse().ok()
    }

    fn workspace_of(&self, id: &str) -> PathBuf {
        PathBuf::from(self.tasks.get_task(id).unwrap().workspace.unwrap())
    }
}

fn file_path(number: usize) -> String {
    format!("d{:03}/f{number}.txt", number % 200)
}

/// `tracked` small files in 200 folders, committed and pushed. 10 files hold `needle-literal`;
/// every tenth holds `marker-N`, so a regex finds `tracked / 10` matches.
fn generate(repo: &Path, tracked: usize, push: bool) {
    for number in 0..tracked {
        let path = repo.join(file_path(number));
        if number < 200 {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
        }
        let mut text = format!("line {number}\n");
        if number % 10 == 0 {
            text += &format!("marker-{number}\n");
        }
        if number < 10 {
            text += "needle-literal\n";
        }
        fs::write(path, text).unwrap();
    }
    run_git(repo, &["add", "-A"]);
    run_git(repo, &["commit", "-q", "-m", "many files"]);
    if push {
        run_git(repo, &["push", "-q", "origin", "main"]);
    }
}

fn edit(root: &Path, count: usize) {
    for number in 0..count {
        let text = format!("edited {number}\nline {number}\n");
        fs::write(root.join(file_path(number)), text).unwrap();
    }
}

/// The create, search, names, changes and delete rows on the 100,000-file repository.
fn big_rows() -> Rows {
    let tracked = env_number("NATAMUX_BENCH_TRACKED", 100_000);
    let changed = env_number("NATAMUX_BENCH_CHANGED", 20_000).min(tracked);
    let harness = Harness::new(true);
    generate(&harness.repo, tracked, true);
    let mut rows = Rows::new();
    let id = harness.task("Big repository");
    let (spawns, start) = (spawn_count(), Instant::now());
    harness.ws.create(&id, None, None).unwrap();
    rows.insert("create_100k_ms".into(), json!(ms3(start.elapsed())));
    rows.insert("create_spawns".into(), json!(spawn_count() - spawns));
    // The service times fetch and checkout; it has no step for setup.
    for step in ["fetch", "checkout"] {
        if let Some(took) = harness.step_ms(step) {
            rows.insert(format!("create_100k_{step}_ms"), json!(took));
        }
    }
    rows.extend(super::create_workers::rows(&harness));
    let worktree = harness.workspace_of(&id);
    rows.extend(search_rows(&harness, &id));
    edit(&worktree, changed);
    rows.extend(changes_rows(&harness, &id, changed));
    rows.extend(main_checkout_rows(&harness, tracked));
    let (spawns, start) = (spawn_count(), Instant::now());
    harness.ws.delete_task_and_workspace(&id, true).unwrap();
    rows.insert("task_delete_100k_ms".into(), json!(ms3(start.elapsed())));
    rows.insert("delete_spawns".into(), json!(spawn_count() - spawns));
    rows
}

fn search_rows(harness: &Harness, id: &str) -> Rows {
    let mut rows = Rows::new();
    let names = (0..3)
        .map(|_| {
            let start = Instant::now();
            let list = harness.ws.file_names(id).unwrap();
            std::hint::black_box(list.files.len());
            start.elapsed()
        })
        .collect();
    rows.insert("file_names_100k_ms".into(), json!(median(names)));
    let literal = SearchQuery {
        term: "needle-literal".into(),
        ..SearchQuery::default()
    };
    let regex = SearchQuery {
        term: r"marker-\d+".into(),
        regex: true,
        ..SearchQuery::default()
    };
    let queries = [
        ("find_in_files_100k_ms", literal),
        ("find_in_files_regex_100k_ms", regex),
    ];
    for (name, query) in queries {
        let start = Instant::now();
        let answer = harness.ws.search(id, &query).unwrap();
        rows.insert(name.into(), json!(ms3(start.elapsed())));
        rows.insert(format!("{name}_matches"), json!(answer.match_count));
    }
    rows
}

/// The Changes reads of the daemon with `changed` files edited in the worktree.
fn changes_rows(harness: &Harness, id: &str, changed: usize) -> Rows {
    let mut rows = Rows::new();
    let start = Instant::now();
    let list = harness.ws.changes(id, true).unwrap();
    rows.insert("changes_fresh_20000_ms".into(), json!(ms3(start.elapsed())));
    rows.insert("changes_count_20000".into(), json!(list.len()));
    if list.len() != changed {
        eprintln!("daemon bench: {} changes, {changed} edited", list.len());
    }
    let gets = (0..5)
        .map(|_| {
            let start = Instant::now();
            let list = harness.ws.changes(id, false).unwrap();
            std::hint::black_box(list.len());
            start.elapsed()
        })
        .collect();
    rows.insert("changes_get_20000_ms".into(), json!(median(gets)));
    // A fresh list drops the kept diffs, so each of these reads its file.
    harness.ws.changes(id, true).unwrap();
    let diffs = (0..10)
        .map(|step| {
            let path = file_path((changed / 2 + step * 7) % changed.max(1));
            let start = Instant::now();
            harness.ws.file_diff(id, &path).unwrap();
            start.elapsed()
        })
        .collect();
    rows.insert("file_diff_20000_ms".into(), json!(median(diffs)));
    let path = file_path(changed / 3);
    let repeats = (0..10)
        .map(|_| {
            let start = Instant::now();
            harness.ws.file_diff(id, &path).unwrap();
            start.elapsed()
        })
        .collect();
    rows.insert("file_diff_repeat_ms".into(), json!(median(repeats)));
    rows
}

/// `list_changes` on the main checkout: 5,000 edited and 2,000 untracked of the tracked files.
fn main_checkout_rows(harness: &Harness, tracked: usize) -> Rows {
    let edited = 5_000.min(tracked / 20);
    let new = 2_000.min(tracked / 50);
    edit(&harness.repo, edited);
    for number in 0..new {
        fs::write(harness.repo.join(format!("new-{number}.txt")), "new\n").unwrap();
    }
    let mut times = Vec::new();
    for _ in 0..4 {
        let start = Instant::now();
        let list = list_changes(&harness.repo, true).unwrap();
        times.push(start.elapsed());
        if list.len() != edited + new {
            eprintln!(
                "daemon bench: {} changes of the main checkout, {} made",
                list.len(),
                edited + new
            );
        }
    }
    // The first run warms the file cache of git.
    let mut rows = Rows::new();
    rows.insert(
        "changes_list_100k_ms".into(),
        json!(median(times.split_off(1))),
    );
    rows
}

/// A burst of 20 creates at once, with a bare origin: how many fetches they run.
fn burst_rows() -> Rows {
    let harness = Harness::new(true);
    generate(&harness.repo, 2_000, true);
    let ids: Vec<String> = (0..20)
        .map(|n| harness.task(&format!("Burst {n}")))
        .collect();
    let (spawns, start) = (spawn_count(), Instant::now());
    std::thread::scope(|scope| {
        for id in &ids {
            let ws = &harness.ws;
            scope.spawn(move || {
                ws.create(id, None, None).unwrap();
            });
        }
    });
    let mut rows = Rows::new();
    rows.insert("create_burst_20_ms".into(), json!(ms3(start.elapsed())));
    rows.insert("create_burst_spawns".into(), json!(spawn_count() - spawns));
    rows
}

/// 300 tasks, each with a worktree of a small repository: the first diff stats of all.
fn diff_stats_rows() -> Rows {
    // A clock the bench moves: the 5-minute age of a stat ends without a wait.
    let time = Arc::new(AtomicI64::new(0));
    let reading = Arc::clone(&time);
    let harness = Harness::with_clock(false, Arc::new(move || reading.load(Ordering::SeqCst)));
    generate(&harness.repo, 50, false);
    for number in 0..300 {
        let id = harness.task(&format!("Stats {number}"));
        let path = harness.root.path().join(format!("stats-wt-{number}"));
        let branch = format!("stats-{number}");
        let args = [
            "worktree",
            "add",
            "-q",
            "-b",
            &branch,
            path.to_str().unwrap(),
        ];
        run_git(&harness.repo, &args);
        let change = WorkspaceChange {
            workspace: Some(path.to_string_lossy().into_owned()),
            branch: Some(branch),
        };
        harness.tasks.record_workspace(&id, change).unwrap();
        fs::write(path.join("d000/f0.txt"), format!("edited {number}\n")).unwrap();
    }
    let start = Instant::now();
    let stats = harness.ws.diff_stats().unwrap();
    let mut rows = Rows::new();
    rows.insert("diff_stats_300_cold_ms".into(), json!(ms3(start.elapsed())));
    rows.insert("diff_stats_300_listed".into(), json!(stats.len()));
    // Git processes in the 10 s from the end of the age, one read a second.
    let age = natamux_daemon::workspaces::diff_stats::DIFF_STATS_MAX_AGE_MS;
    let spawns = spawn_count();
    for second in 0..10 {
        time.store(age + second * 1000, Ordering::SeqCst);
        harness.ws.diff_stats().unwrap();
    }
    rows.insert(
        "diff_stats_300_expiry_spawns".into(),
        json!(spawn_count() - spawns),
    );
    rows
}

/// `GET /repos` with 40 projects, each a git repository.
fn repos_rows() -> Rows {
    let root = TempDir::new("repos-40");
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    let mut entries = Vec::new();
    for number in 0..40 {
        let dir = root.path().join(format!("project-{number}"));
        fs::create_dir(&dir).unwrap();
        run_git(&dir, &["init", "-q", "-b", "main"]);
        let name = format!("p{number}");
        entries.push(json!({ "id": name, "name": name, "path": dir }));
    }
    fs::write(data.join("repos.json"), Value::Array(entries).to_string()).unwrap();
    let repos = Repos::new(&data, system_clock());
    let times = (0..11)
        .map(|_| {
            let start = Instant::now();
            let list = repos.list().unwrap();
            std::hint::black_box(list.len());
            start.elapsed()
        })
        .collect::<Vec<_>>();
    let mut rows = Rows::new();
    rows.insert(
        "repos_list_40_ms".into(),
        json!(median(times[1..].to_vec())),
    );
    rows
}

/// A git call of the daemon against a bare `git` process: the cost the wrapper adds, in us.
fn overhead_rows() -> Rows {
    let (_root, repo) = test_repo();
    let args = ["rev-parse", "HEAD"];
    let run = |through_daemon: bool| {
        let times: Vec<Duration> = (0..31)
            .map(|_| {
                let start = Instant::now();
                if through_daemon {
                    git(&repo, &args, None, &[]).unwrap();
                } else {
                    let out = Command::new("git").args(args).current_dir(&repo).output();
                    std::hint::black_box(out.unwrap().stdout.len());
                }
                start.elapsed()
            })
            .collect();
        median(times[1..].to_vec())
    };
    let (bare, wrapped) = (run(false), run(true));
    let mut rows = Rows::new();
    rows.insert(
        "git_call_overhead_us".into(),
        json!(((wrapped - bare) * 1000.0).round()),
    );
    rows
}

pub fn rows() -> Rows {
    let mut rows = Rows::new();
    let size = env_number("NATAMUX_BENCH_CHANGED", 20_000);
    rows.extend(super::guarded("changes_list_20000", move || {
        let time = super::folder_scan::changes_list(size, size, 0);
        Rows::from_iter([("changes_list_20000_ms".to_string(), json!(time))])
    }));
    rows.extend(super::guarded("big_repo", big_rows));
    rows.extend(super::guarded("create_burst", burst_rows));
    rows.extend(super::guarded("diff_stats_300", diff_stats_rows));
    rows.extend(super::guarded("repos_list_40", repos_rows));
    rows.extend(super::guarded("git_call_overhead", overhead_rows));
    rows.extend(super::guarded("graph", super::history_usage::graph_rows));
    rows.extend(super::guarded(
        "usage_100mb",
        super::history_usage::usage_rows,
    ));
    rows
}
