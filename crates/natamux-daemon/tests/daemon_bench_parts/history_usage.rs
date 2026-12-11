//! T-0438 A5, A6: the history graph row and the usage reader row, split from `big_repo.rs` to keep
//! that file small. They use its harness and helpers.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use natamux_daemon::agents::usage_service::{UsageOptions, UsageService};
use natamux_git::test_support::run_git;
use serde_json::json;

use super::big_repo::{Harness, Rows, env_number, median, ms3};

/// A linear history of `commits` with `refs` branches, made by one `git fast-import`.
fn generate_history(repo: &Path, commits: usize, refs: usize) {
    use std::io::Write;
    let mut child = Command::new("git")
        .args(["fast-import", "--quiet"])
        .current_dir(repo)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = std::io::BufWriter::new(child.stdin.take().unwrap());
    for number in 1..=commits {
        let text = format!("{number}\n");
        write!(
            input,
            "commit refs/heads/hist\nmark :{number}\ncommitter Bench <b@example.com> {} +0000\n\
             data 1\nc\nM 100644 inline history.txt\ndata {}\n{text}\n",
            1_700_000_000 + number,
            text.len()
        )
        .unwrap();
    }
    for branch in 0..refs {
        let mark = (branch + 1) * (commits / refs.max(1)).max(1);
        write!(
            input,
            "reset refs/heads/b{branch}\nfrom :{}\n\n",
            mark.min(commits)
        )
        .unwrap();
    }
    drop(input);
    assert!(child.wait().unwrap().success(), "git fast-import failed");
    // `main` already has a commit: git refuses to move a branch to a history that lacks it.
    run_git(repo, &["update-ref", "refs/heads/main", "refs/heads/hist"]);
    run_git(repo, &["reset", "-q", "--hard", "main"]);
}

/// The history graph of a task in a repository of 200,000 commits and 5,000 refs.
pub(super) fn graph_rows() -> Rows {
    let commits = env_number("NATAMUX_BENCH_COMMITS", 200_000);
    let harness = Harness::new(false);
    generate_history(
        &harness.repo,
        commits,
        env_number("NATAMUX_BENCH_REFS", 5_000),
    );
    let id = harness.task("History");
    harness.ws.create(&id, None, None).unwrap();
    let times = (0..3)
        .map(|_| {
            let start = Instant::now();
            let graph = harness.ws.graph(&id, true).unwrap();
            std::hint::black_box(graph.commits.len());
            start.elapsed()
        })
        .collect();
    let mut rows = Rows::new();
    rows.insert("graph_read_ms".into(), json!(median(times)));
    rows
}

/// The usage reader on a transcript of about 100 MB.
pub(super) fn usage_rows() -> Rows {
    let dir = super::loads::temp_dir("usage-100mb");
    let home = dir.join("home");
    let file = home.join(".claude/projects/bench/usage.jsonl");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::create_dir_all(dir.join("data")).unwrap();
    let user = format!(
        "{{\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":\"{}\"}}}}\n",
        "u".repeat(900)
    );
    let assistant = format!(
        "{{\"type\":\"assistant\",\"message\":{{\"model\":\"claude-sonnet\",\"role\":\"assistant\",\
         \"content\":\"{}\",\"usage\":{{\"input_tokens\":120,\"output_tokens\":80,\
         \"cache_read_input_tokens\":4000,\"cache_creation_input_tokens\":200}}}}}}\n",
        "a".repeat(700)
    );
    let mut text = String::new();
    while text.len() < 4 * 1024 * 1024 {
        text += &user.repeat(9);
        text += &assistant;
    }
    {
        use std::io::Write;
        let mut out = std::io::BufWriter::new(fs::File::create(&file).unwrap());
        for _ in 0..25 {
            out.write_all(text.as_bytes()).unwrap();
        }
    }
    let usage = UsageService::new(UsageOptions {
        data_dir: dir.join("data"),
        bus: None,
        home,
        read_delay: Duration::ZERO,
    });
    let start = Instant::now();
    usage.seen(
        "T-0001",
        Some("implement"),
        "claude-code",
        file.to_str().unwrap(),
    );
    usage.settle();
    let took = ms3(start.elapsed());
    fs::remove_dir_all(&dir).ok();
    let mut rows = Rows::new();
    rows.insert("usage_read_100mb_ms".into(), json!(took));
    rows
}
