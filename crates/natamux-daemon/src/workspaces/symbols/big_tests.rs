//! A generated big repository: the times and the memory of the index are logged, not asserted
//! (T-0434, acceptance 10 and 11). Small by default; the daemon-bench CI job runs the spec size with
//! `NATAMUX_BIG_FILES=40000 NATAMUX_BIG_WORKTREES=13` and `--nocapture`. Lines start with `index_`.
//! With `NATAMUX_BENCH=1` the sizes are 100,000 files and 13 worktrees (T-0438), and with
//! `NATAMUX_INDEX_JSON=<file>` the numbers are also written there as one JSON object.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::Instant;

use natamux_git::test_support::{run_git, test_repo};
use natamux_proto::workspaces::symbols::{DefinitionQuery, UsageQuery};

use super::tests::{commit_all, jobs, write};
use super::*;
use crate::workspaces::symbols::queue::pool_size;
use crate::workspaces::symbols::resolve::{definitions, search};
use crate::workspaces::symbols::usages::{USAGE_TIME, usages};

fn php_file(n: usize) -> String {
    let mut text = format!(
        "<?php\nnamespace App\\N{};\nclass C{n} extends Base\n{{\n",
        n % 40
    );
    for m in 0..28 {
        // One call of `hotspot` in every 100th file: the usages bench finds 1,000 of them.
        if m == 0 && n.is_multiple_of(100) {
            text.push_str("    public function first() { return $this->hotspot(); }\n\n");
        }
        text.push_str(&format!(
            "    /** @return int */\n    public function method{m}(int $a, string $b): int\n    {{\n        return $a + {m};\n    }}\n\n"
        ));
    }
    text.push_str("}\n");
    text
}

fn generate(dir: &Path, files: usize) {
    for n in 0..files {
        let (path, text) = match n % 10 {
            // 4 of 10 files are PHP (16 000 of 40 000), half of them with a custom extension.
            0..=1 => (format!("php/d{}/C{n}.phpx", n % 20), php_file(n)),
            2..=3 => (format!("php/d{}/L{n}.php", n % 20), php_file(n)),
            4..=5 => (
                format!("js/d{}/m{n}.js", n % 20),
                format!("export function run{n}(a) {{\n  return a + {n};\n}}\n"),
            ),
            6..=7 => (
                format!("ts/d{}/t{n}.ts", n % 20),
                format!("export class T{n} {{\n  go(): number {{ return {n}; }}\n}}\n"),
            ),
            _ => (
                format!("tpl/d{}/v{n}.tpl", n % 20),
                "<div></div>\n".to_string(),
            ),
        };
        write(dir, &path, &text);
    }
    write(
        dir,
        "php/Base.php",
        "<?php\nclass Base { public function save() {} public function hotspot() {} }\n",
    );
    commit_all(dir);
}

/// `small` for a plain test run, `bench` when `NATAMUX_BENCH=1`; the variable `name` wins.
fn env_number(name: &str, small: usize, bench: usize) -> usize {
    let default = if std::env::var("NATAMUX_BENCH").as_deref() == Ok("1") {
        bench
    } else {
        small
    };
    std::env::var(name)
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(default)
}

/// Prints a number as `index_*=value` and keeps it for the JSON file.
#[derive(Default)]
struct Numbers(serde_json::Map<String, serde_json::Value>);

impl Numbers {
    fn put(&mut self, name: &str, value: serde_json::Value) {
        println!("{name}={value}");
        self.0.insert(name.to_string(), value);
    }

    fn save(&self) {
        if let Ok(path) = std::env::var("NATAMUX_INDEX_JSON") {
            let text = serde_json::Value::Object(self.0.clone()).to_string();
            std::fs::write(path, text).unwrap();
        }
    }
}

/// A new worktree of `dir` with one changed file, built; returns the time and the parsed count.
fn add_worktree(
    root: &Path,
    dir: &Path,
    repo: &Arc<RepoIndex>,
    n: usize,
) -> (Arc<WorktreeIndex>, u128, u64) {
    let path = root.join(format!("wt{n}"));
    let branch = format!("b{n}");
    run_git(
        dir,
        &["worktree", "add", "-b", &branch, path.to_str().unwrap()],
    );
    let text = format!("<?php\nclass Base {{ public function save() {{}} }} // {n}\n");
    write(&path, "php/Base.php", &text);
    let parsed = repo.parsed.load(Ordering::SeqCst);
    let started = Instant::now();
    let worktree = WorktreeIndex::new(path, repo);
    worktree.ensure_fresh(&jobs(), Some("phpx:PHP")).unwrap();
    let millis = started.elapsed().as_millis();
    (
        worktree,
        millis,
        repo.parsed.load(Ordering::SeqCst) - parsed,
    )
}

fn p95_us(mut times: Vec<f64>) -> f64 {
    times.sort_by(f64::total_cmp);
    times[((times.len() - 1) as f64 * 0.95).round() as usize].round()
}

fn log_definitions(main: &WorktreeIndex, numbers: &mut Numbers) -> usize {
    let query = DefinitionQuery {
        name: "save".into(),
        want: "method".into(),
        class: Some("C0".into()),
        from: "php/d0/C0.phpx".into(),
        types: "phpx:PHP".into(),
        ..DefinitionQuery::default()
    };
    let snapshot = main.snapshot();
    let types = Types::parse("phpx:PHP");
    let started = Instant::now();
    let answer = definitions(&snapshot, &query, &types);
    println!("index_definitions_us={}", started.elapsed().as_micros());
    println!("index_definitions_target_ms=50");
    let started = Instant::now();
    let found = search(&snapshot, "mthd1");
    println!("index_search_us={}", started.elapsed().as_micros());
    println!("index_search_hits={}", found.hits.len());
    // Many queries, as a user clicking: the p95 is the row.
    let asked: Vec<f64> = (0..200)
        .map(|step| {
            let query = DefinitionQuery {
                name: format!("method{}", step % 10),
                class: Some(format!("C{}", step % 50)),
                ..query.clone()
            };
            let started = Instant::now();
            std::hint::black_box(definitions(&snapshot, &query, &types));
            started.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    numbers.put("index_definitions_p95_us", p95_us(asked).into());
    let words = ["method1", "mthd2", "C9", "Base", "go"];
    let searched: Vec<f64> = (0..200)
        .map(|step| {
            let started = Instant::now();
            std::hint::black_box(search(&snapshot, words[step % words.len()]));
            started.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    numbers.put("index_search_p95_us", p95_us(searched).into());
    answer.hits.len()
}

/// p95 in us of the first page of the usages of a name with 1,000 matches (T-0443).
fn log_usages(main: &WorktreeIndex, numbers: &mut Numbers) {
    let snapshot = main.snapshot();
    let types = Types::parse("phpx:PHP");
    let ask = DefinitionQuery {
        name: "hotspot".into(),
        want: "method".into(),
        class: Some("Base".into()),
        types: "phpx:PHP".into(),
        ..DefinitionQuery::default()
    };
    let declared = definitions(&snapshot, &ask, &types).hits.remove(0);
    let query = UsageQuery {
        name: "hotspot".into(),
        kind: "method".into(),
        class: Some("Base".into()),
        path: declared.path,
        row: declared.row,
        column: declared.column,
        types: "phpx:PHP".into(),
        ..UsageQuery::default()
    };
    let times: Vec<f64> = (0..10)
        .map(|_| {
            let started = Instant::now();
            let page = usages(&main.path, &snapshot, &query, USAGE_TIME, &|| false).unwrap();
            assert!(!page.usages.is_empty());
            started.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    numbers.put("index_usages_p95_us", p95_us(times).into());
}

/// The heap of the index: blobs and interned names once, the paths and pairs of the main
/// worktree, and what each extra worktree adds. The budget is 60 MB + 2 MB per extra worktree.
fn log_heap(repo: &RepoIndex, main: &WorktreeIndex, extra: &[Arc<WorktreeIndex>]) {
    let store = repo.lock_store().approx_bytes();
    let paths: usize = main
        .snapshot()
        .files
        .iter()
        .map(|(p, _)| p.len() + 16)
        .sum();
    let main_bytes = main.approx_bytes() + paths;
    let more: usize = extra.iter().map(|w| w.approx_bytes()).sum();
    let total = store + main_bytes + more;
    let budget = (60 + 2 * extra.len()) as f64;
    println!("index_heap_store_kb={}", store / 1024);
    println!("index_heap_main_worktree_kb={}", main_bytes / 1024);
    println!("index_heap_extra_worktrees_kb={}", more / 1024);
    println!("index_heap_total_mb={:.1}", total as f64 / 1024.0 / 1024.0);
    println!("index_heap_budget_mb={budget}");
}

#[test]
fn a_big_generated_worktree_builds_and_a_second_one_is_quick() {
    let files = env_number("NATAMUX_BIG_FILES", 2_000, 100_000);
    // The main checkout counts as one worktree.
    let worktrees = env_number("NATAMUX_BIG_WORKTREES", 5, 13).max(2);
    let mut numbers = Numbers::default();
    let (root, dir) = test_repo();
    generate(&dir, files);
    let repo = RepoIndex::new("big", None);

    let started = Instant::now();
    let main = WorktreeIndex::new(dir.clone(), &repo);
    let built = main.ensure_fresh(&jobs(), Some("phpx:PHP"));
    let first = repo.parsed.load(Ordering::SeqCst);
    numbers.put("index_build_100k_ok", built.is_ok().into());
    numbers.put("index_files", files.into());
    numbers.put(
        "index_build_100k_ms",
        (started.elapsed().as_millis() as u64).into(),
    );
    println!("index_first_build_ms={}", started.elapsed().as_millis());
    built.unwrap();
    println!("index_first_build_target_ms=20000");
    println!("index_first_build_parsed={first}");
    println!("index_pool_size={}", pool_size());

    let mut extra = Vec::new();
    for n in 0..worktrees - 1 {
        let (worktree, millis, parsed) = add_worktree(root.path(), &dir, &repo, n);
        println!("index_worktree_{n}_ready_ms={millis}");
        println!("index_worktree_{n}_parsed={parsed}");
        // Acceptance 11: only the changed file is parsed, not the PHP files again.
        assert!(parsed < 200, "worktree {n} parsed {parsed} files");
        extra.push(worktree);
    }
    println!("index_worktrees={worktrees}");
    println!("index_second_worktree_target_ms=2000");

    let hits = log_definitions(&main, &mut numbers);
    log_usages(&main, &mut numbers);
    log_heap(&repo, &main, &extra);
    numbers.save();
    // Every file was parsed once for the whole project, whatever the worktree count.
    assert!(repo.parsed.load(Ordering::SeqCst) <= files as u64 + 8 + worktrees as u64);
    assert!(hits > 0);
}
