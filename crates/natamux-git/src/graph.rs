//! Ports `packages/daemon/src/git/graph.ts`: the start of a branch, the history of a task branch,
//! and where it stands against `origin`.

use std::collections::HashSet;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::ErrorKind;
use std::path::Path;
use std::time::Duration;

use natamux_core::js::js_trim;
use natamux_proto::workspaces::changes::MAX_GRAPH_COMMITS;
use natamux_proto::workspaces::workspace::{GitGraph, GraphCommit, PushStatus};

use crate::egress::{RemoteOp, git_remote};
use crate::exec::{GitError, checked_ref, current_branch, git, git_dirs};
use crate::repair::{tree_readable, with_fetch_lock};

/// `FIELD`: the separator of the fields of one log record.
pub const FIELD: &str = "\u{1f}";
const LOG_FORMAT: &str = "%H%x1f%P%x1f%an%x1f%aI%x1f%D%x1f%s";

/// A fetch that hangs (no network) must not hold up a new workspace for long.
pub(crate) const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

fn run(cwd: &Path, args: &[&str]) -> Result<String, GitError> {
    git(cwd, args, None, &[])
}

/// The remote branch that `branch` follows, such as "origin/main". None without one.
fn upstream_of(repo_dir: &Path, branch: &str) -> Option<String> {
    let name = format!("{branch}@{{upstream}}");
    let out = run(
        repo_dir,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", &name],
    )
    .ok()?;
    let name = js_trim(&out);
    (!name.is_empty()).then(|| name.to_string())
}

/// Where new work from `branch` starts: its remote branch when the local branch is behind it, so
/// a branch that was not pulled does not start tasks from old code. Local commits that are not
/// pushed win. None: the local branch.
pub fn start_ref(repo_dir: &Path, branch: &str) -> Option<String> {
    checked_ref(branch).ok()?;
    let upstream = upstream_of(repo_dir, branch)?;
    run(
        repo_dir,
        &["merge-base", "--is-ancestor", branch, &upstream],
    )
    .ok()?;
    Some(upstream)
}

/// The remote and the branch of that remote (`refs/heads/<name>`) that `branch` follows. None
/// without one, or for an upstream in this repository (remote `.`).
pub fn upstream_parts(repo_dir: &Path, branch: &str) -> Option<(String, String)> {
    let config = |key: &str| {
        let name = format!("branch.{branch}.{key}");
        run(repo_dir, &["config", "--get", &name]).ok()
    };
    let (remote, merge) = (config("remote")?, config("merge")?);
    // Both become arguments: a value such as `--upload-pack=<cmd>` would run a command.
    let remote = checked_ref(js_trim(&remote)).ok()?;
    let merge = checked_ref(js_trim(&merge)).ok()?;
    (remote != ".").then(|| (remote.to_string(), merge.to_string()))
}

/// Brings the remote branch of `branch` up to date. The local branch does not move. A branch
/// with no remote is not an error. Without a network the work can start from what is known, so
/// the caller decides what a failure means.
pub fn fetch_upstream(repo_dir: &Path, branch: &str) -> Result<(), GitError> {
    let Some((remote, merge)) = upstream_parts(repo_dir, branch) else {
        return Ok(());
    };
    // A fetch of a URL updates no remote-tracking ref by itself, so the pinned call names it.
    let short = merge.strip_prefix("refs/heads/").unwrap_or(&merge);
    let tracking = format!("+{merge}:refs/remotes/{remote}/{short}");
    let args = |to: &str, pinned: bool| {
        let spec = if pinned {
            tracking.as_str()
        } else {
            merge.as_str()
        };
        ["fetch", "--quiet", to, spec].map(str::to_string).to_vec()
    };
    let fetched = with_fetch_lock(repo_dir, || {
        git_remote(
            repo_dir,
            RemoteOp::Fetch,
            &remote,
            &args,
            Some(FETCH_TIMEOUT),
            &[],
        )
    });
    if fetched.is_ok() {
        commit_graph::write_in_background(repo_dir);
    }
    fetched.map(|_| ())
}

/// What a fetch of one branch of origin found.
#[derive(Debug)]
pub struct OriginFetch {
    /// `origin/<name>` is known after the fetch, with its files: without a network, a copy
    /// fetched earlier counts.
    pub known: bool,
    /// `origin/<name>` is there, but git cannot read its files: the repository lost them.
    pub broken: bool,
    /// Why the fetch failed, also when origin has no such branch.
    pub error: Option<GitError>,
}

/// Fetches branch `name` of origin into `origin/<name>`, also one never fetched before. True when
/// `origin/<name>` is known after: without a network, a copy fetched earlier still counts.
pub fn fetch_origin_branch(repo_dir: &Path, name: &str) -> bool {
    fetch_origin_branch_report(repo_dir, name).known
}

/// `fetch_origin_branch`, with the error of the fetch.
pub fn fetch_origin_branch_report(repo_dir: &Path, name: &str) -> OriginFetch {
    // A name such as `*` or `a:b` would make another refspec.
    let local = format!("refs/remotes/origin/{name}");
    if run(repo_dir, &["check-ref-format", &local]).is_err() {
        return OriginFetch {
            known: false,
            broken: false,
            error: None,
        };
    }
    let refspec = format!("+refs/heads/{name}:{local}");
    let args = |to: &str, _: bool| {
        ["fetch", "--quiet", "--no-tags", to, refspec.as_str()]
            .map(str::to_string)
            .to_vec()
    };
    let fetched = with_fetch_lock(repo_dir, || {
        git_remote(
            repo_dir,
            RemoteOp::Fetch,
            "origin",
            &args,
            Some(FETCH_TIMEOUT),
            &[],
        )
    });
    if fetched.is_ok() {
        commit_graph::write_in_background(repo_dir);
    }
    let commit = format!("{local}^{{commit}}");
    let there = run(repo_dir, &["rev-parse", "--verify", "--quiet", &commit]).is_ok();
    let readable = there && tree_readable(repo_dir, &local);
    OriginFetch {
        known: readable,
        broken: there && !readable,
        error: fetched.err(),
    }
}

/// True when origin's answer to a fetch says it has no such branch (not a network failure).
pub fn no_such_remote_branch(error: &GitError) -> bool {
    error.0.contains("couldn't find remote ref")
}

/// True when the repository has a remote called `name`.
pub fn has_remote(repo_dir: &Path, name: &str) -> bool {
    checked_ref(name).is_ok() && run(repo_dir, &["remote", "get-url", name]).is_ok()
}

/// True when commit `older` is in the history of `newer`, or is `newer`.
pub fn is_ancestor(repo_dir: &Path, older: &str, newer: &str) -> bool {
    let (Ok(older), Ok(newer)) = (checked_ref(older), checked_ref(newer)) else {
        return false;
    };
    run(repo_dir, &["merge-base", "--is-ancestor", older, newer]).is_ok()
}

/// "HEAD -> natamux/t-0001, tag: v1, main" becomes ["natamux/t-0001", "tag: v1", "main"].
/// "origin/HEAD" is left out: it only repeats the default branch of the remote.
pub fn parse_refs(decoration: &str) -> Vec<String> {
    decoration
        .split(", ")
        .map(js_trim)
        .filter(|name| !name.is_empty() && *name != "HEAD" && !name.ends_with("/HEAD"))
        .map(|name| name.strip_prefix("HEAD -> ").unwrap_or(name).to_string())
        .collect()
}

/// Reads `git log -z` in `LOG_FORMAT`: one NUL-ended record per commit, fields split by `FIELD`.
pub fn parse_log(output: &str, is_on_branch: &dyn Fn(&str) -> bool) -> Vec<GraphCommit> {
    let mut commits = Vec::new();
    for record in output.split('\0') {
        let record = record.strip_prefix('\n').unwrap_or(record);
        let fields: Vec<&str> = record.split(FIELD).collect();
        if fields.len() < 6 || fields[0].is_empty() {
            continue;
        }
        commits.push(GraphCommit {
            hash: fields[0].to_string(),
            parents: if fields[1].is_empty() {
                Vec::new()
            } else {
                fields[1].split(' ').map(str::to_string).collect()
            },
            author: fields[2].to_string(),
            date: fields[3].to_string(),
            subject: fields[5..].join(FIELD),
            refs: parse_refs(fields[4]),
            on_branch: is_on_branch(fields[0]),
        });
    }
    commits
}

pub fn lines(output: &str) -> Vec<&str> {
    output.split('\n').filter(|line| !line.is_empty()).collect()
}

/// Whether origin has `branch`, by the remote-tracking ref that a push or a fetch left. No network.
pub fn has_remote_branch(worktree: &Path, branch: &str) -> Result<bool, GitError> {
    let remote_ref = format!("refs/remotes/origin/{branch}");
    let out = run(
        worktree,
        &["for-each-ref", "--format=%(refname)", &remote_ref],
    )?;
    Ok(lines(&out).contains(&remote_ref.as_str()))
}

/// The branches origin has, by the remote-tracking refs, as `has_remote_branch` tells them. No
/// network. All worktrees of a repository share its refs, so one call answers all their branches.
pub fn remote_branches(worktree: &Path) -> Result<HashSet<String>, GitError> {
    let out = run(
        worktree,
        &["for-each-ref", "--format=%(refname)", "refs/remotes/origin"],
    )?;
    Ok(lines(&out)
        .into_iter()
        .filter_map(|name| name.strip_prefix("refs/remotes/origin/"))
        .map(str::to_string)
        .collect())
}

/// `Number(x)` of a count that git printed: 0 for what is not a number.
fn count_of(text: &str) -> u64 {
    js_trim(text).parse().unwrap_or(0)
}

/// The two numbers of `rev-list --left-right --count`.
fn count_pair(output: &str) -> (u64, u64) {
    let mut numbers = output.split_whitespace();
    (
        numbers.next().map_or(0, count_of),
        numbers.next().map_or(0, count_of),
    )
}

/// Compares `branch` with its copy on origin. Uses the remote-tracking refs as they are: no fetch.
/// Not `@{upstream}`, because a branch made from origin/main tracks origin/main.
pub fn read_push_status(worktree: &Path, branch: &str) -> Result<PushStatus, GitError> {
    if !lines(&run(worktree, &["remote"])?).contains(&"origin") {
        return Ok(PushStatus::None);
    }
    if !has_remote_branch(worktree, branch)? {
        let count = run(
            worktree,
            &[
                "rev-list",
                "--count",
                "HEAD",
                "--not",
                "--remotes=origin",
                "--",
            ],
        )?;
        return Ok(PushStatus::New {
            unpushed: count_of(&count),
        });
    }
    let range = format!("HEAD...refs/remotes/origin/{branch}");
    let counts = run(
        worktree,
        &["rev-list", "--left-right", "--count", &range, "--"],
    )?;
    let (unpushed, unpulled) = count_pair(&counts);
    Ok(PushStatus::Tracked { unpushed, unpulled })
}

/// The history of the worktree's branch and of `base`, newest first, in the order git draws a
/// graph.
pub fn read_git_graph(
    worktree: &Path,
    base: Option<&str>,
    limit: usize,
) -> Result<GitGraph, GitError> {
    let head = js_trim(&run(worktree, &["rev-parse", "HEAD"])?).to_string();
    let branch = current_branch(worktree);
    let compare_to =
        base.filter(|base| Some(*base) != branch.as_deref() && checked_ref(base).is_ok());

    let max_count = format!("--max-count={}", limit + 1);
    let format = format!("--format={LOG_FORMAT}");
    let mut args = vec!["log", "-z", "--topo-order", &max_count, &format, "HEAD"];
    args.extend(compare_to);
    args.push("--");
    let log = run(worktree, &args)?;

    let mut ahead = None;
    let mut behind = None;
    let mut own: Option<HashSet<String>> = None;
    if let Some(compare_to) = compare_to {
        let range = format!("HEAD...{compare_to}");
        let counts = run(
            worktree,
            &["rev-list", "--left-right", "--count", &range, "--"],
        )?;
        let (left, right) = count_pair(&counts);
        ahead = Some(left);
        behind = Some(right);
        let since = format!("{compare_to}..HEAD");
        let listed = run(worktree, &["rev-list", &max_count, &since, "--"])?;
        own = Some(lines(&listed).into_iter().map(str::to_string).collect());
    }

    let is_on_branch = |hash: &str| own.as_ref().is_none_or(|set| set.contains(hash));
    let mut commits = parse_log(&log, &is_on_branch);
    let truncated = commits.len() > limit;
    commits.truncate(limit);
    let push = match &branch {
        Some(name) => Some(read_push_status(worktree, name)?),
        None => None,
    };
    Ok(GitGraph {
        branch,
        head,
        base: compare_to.map(str::to_string),
        ahead,
        behind,
        push,
        commits,
        truncated,
    })
}

/// A hash of what `read_git_graph` reads besides the commits, which never change: the HEAD of
/// the worktree, every ref (loose and packed), the files that name the remotes, and the shallow
/// list. The same hash gives the same graph, so a caller may keep a graph without running git.
/// None when a file cannot be read or the refs are kept in a way this does not read: ask git.
pub fn graph_inputs(worktree: &Path, base: Option<&str>) -> Option<u64> {
    let (git_dir, common) = git_dirs(worktree)?;
    // The reftable ref store keeps refs in binary tables that change in place.
    if common.join("reftable").exists() {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    base.hash(&mut hasher);
    git_dir.hash(&mut hasher);
    fs::read(git_dir.join("HEAD")).ok()?.hash(&mut hasher);
    for file in ["packed-refs", "config", "shallow", "info/grafts"] {
        read_if_there(&common.join(file))?.hash(&mut hasher);
    }
    read_if_there(&git_dir.join("config.worktree"))?.hash(&mut hasher);
    for folder in ["refs", "remotes", "branches"] {
        hash_folder(&common.join(folder), &mut hasher)?;
    }
    // Refs of one worktree only, such as `refs/bisect`.
    if git_dir != common {
        hash_folder(&git_dir.join("refs"), &mut hasher)?;
    }
    Some(hasher.finish())
}

// Some(None) for a file that is not there; None for one that cannot be read.
fn read_if_there(path: &Path) -> Option<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Some(Some(bytes)),
        Err(error) if error.kind() == ErrorKind::NotFound => Some(None),
        Err(_) => None,
    }
}

// Every file under `folder`, by name, size, time and inode (not content), in a fixed order.
fn hash_folder(folder: &Path, hasher: &mut DefaultHasher) -> Option<()> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            0u8.hash(hasher);
            return Some(());
        }
        Err(_) => return None,
    };
    let mut entries = entries.collect::<Result<Vec<_>, _>>().ok()?;
    entries.sort_by_key(|entry| entry.file_name());
    1u8.hash(hasher);
    for entry in entries {
        entry.file_name().hash(hasher);
        if entry.file_type().ok()?.is_dir() {
            2u8.hash(hasher);
            hash_folder(&entry.path(), hasher)?;
        } else {
            // Time and size, not the bytes: a ref is a 41-byte file that git replaces by rename,
            // so every update gives a new time. Reading thousands of ref files was the cost.
            3u8.hash(hasher);
            let meta = entry.metadata().ok()?;
            meta.len().hash(hasher);
            meta.modified().ok()?.hash(hasher);
            // Git replaces a ref by rename, so the inode also moves: it covers a coarse clock.
            #[cfg(unix)]
            std::os::unix::fs::MetadataExt::ino(&meta).hash(hasher);
        }
    }
    4u8.hash(hasher);
    Some(())
}

/// `MAX_GRAPH_COMMITS`, for callers that take the default limit.
pub const DEFAULT_LIMIT: usize = MAX_GRAPH_COMMITS;

#[path = "graph_commit_graph.rs"]
mod commit_graph;

#[cfg(test)]
#[path = "graph_push_tests.rs"]
mod push_tests;
#[cfg(test)]
#[path = "graph_tests.rs"]
mod tests;
