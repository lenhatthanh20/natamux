//! A generated big repository: the times and the memory of the index are logged, not asserted
//! (T-0434, acceptance 10 and 11). Small by default; the daemon-bench CI job runs the spec size with
//! `NATAMUX_BIG_FILES=40000 NATAMUX_BIG_WORKTREES=13` and `--nocapture`. Lines start with `index_`.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::Instant;

use natamux_git::test_support::{run_git, test_repo};
use natamux_proto::workspaces::symbols::DefinitionQuery;

use super::tests::{commit_all, jobs, write};
use super::*;
use crate::workspaces::symbols::queue::pool_size;
use crate::workspaces::symbols::resolve::{definitions, search};

fn php_file(n: usize) -> String {
    let mut text = format!(
        "<?php\nnamespace App\\N{};\nclass C{n} extends Base\n{{\n",
        n % 40
    );
    for m in 0..28 {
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
        "<?php\nclass Base { public function save() {} }\n",
    );
    commit_all(dir);
}

fn env_number(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(default)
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

fn log_definitions(main: &WorktreeIndex) -> usize {
    let query = DefinitionQuery {
        name: "save".into(),
        want: "method".into(),
        class: Some("C0".into()),
        from: "php/d0/C0.phpx".into(),
        types: "phpx:PHP".into(),
        ..DefinitionQuery::default()
    };
    let snapshot = main.snapshot();
    let started = Instant::now();
    let answer = definitions(&snapshot, &query, &Types::parse("phpx:PHP"));
    println!("index_definitions_us={}", started.elapsed().as_micros());
    println!("index_definitions_target_ms=50");
    let started = Instant::now();
    let found = search(&snapshot, "mthd1");
    println!("index_search_us={}", started.elapsed().as_micros());
    println!("index_search_hits={}", found.hits.len());
    answer.hits.len()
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
    let files = env_number("NATAMUX_BIG_FILES", 2_000);
    // The main checkout counts as one worktree.
    let worktrees = env_number("NATAMUX_BIG_WORKTREES", 5).max(2);
    let (root, dir) = test_repo();
    generate(&dir, files);
    let repo = RepoIndex::new("big", None);

    let started = Instant::now();
    let main = WorktreeIndex::new(dir.clone(), &repo);
    main.ensure_fresh(&jobs(), Some("phpx:PHP")).unwrap();
    let first = repo.parsed.load(Ordering::SeqCst);
    println!("index_files={files}");
    println!("index_first_build_ms={}", started.elapsed().as_millis());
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

    let hits = log_definitions(&main);
    log_heap(&repo, &main, &extra);
    // Every file was parsed once for the whole project, whatever the worktree count.
    assert!(repo.parsed.load(Ordering::SeqCst) <= files as u64 + 8 + worktrees as u64);
    assert!(hits > 0);
}
