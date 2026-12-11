//! T-0438 C-W1 spike: the time of the same worktree add with `checkout.workers=0` passed on the
//! command line, next to `create_100k_ms`. Product code does not change; this row says whether a
//! change is worth it.

use std::time::Instant;

use natamux_git::exec::git;
use serde_json::json;

use super::big_repo::{Harness, Rows, ms3};

/// Adds a second worktree of the repository of `harness` with the workers passed per call, then
/// removes it, so the rows after this one see the repository as before.
pub(super) fn rows(harness: &Harness) -> Rows {
    let mut rows = Rows::new();
    let Some(parent) = harness.repo.parent() else {
        return rows;
    };
    let path = parent.join("workers-worktree");
    let path_text = path.to_string_lossy().into_owned();
    let add = [
        "-c",
        "checkout.workers=0",
        "worktree",
        "add",
        "--no-track",
        "-b",
        "bench-workers",
        path_text.as_str(),
        "HEAD",
    ];
    let start = Instant::now();
    if git(&harness.repo, &add, None, &[]).is_ok() {
        rows.insert("create_100k_workers_ms".into(), json!(ms3(start.elapsed())));
    }
    let _ = git(
        &harness.repo,
        &["worktree", "remove", "--force", &path_text],
        None,
        &[],
    );
    let _ = git(&harness.repo, &["branch", "-D", "bench-workers"], None, &[]);
    rows
}
