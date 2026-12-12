//! Ports `packages/daemon/src/git/branches.ts`: the branches of a repository, and the deletes
//! of a branch that is done with.

use std::path::Path;

use natamux_core::js::js_trim;
use natamux_proto::projects::repo::{BranchList, ORIGIN_PREFIX};
use serde_json::{Value, json};

use crate::changes::locale_compare;
use crate::egress::{RemoteOp, git_remote};
use crate::exec::{GitError, checked_ref, current_branch, git};
use crate::graph::FETCH_TIMEOUT;
use crate::ref_files::{origin_head_branch, ref_is_absent};

/// `GET /git/branches` as Node sends it: `branches`, `current`, `defaultBranch`, in this order.
pub fn branch_list_json(list: &BranchList) -> Value {
    json!({
        "branches": list.branches,
        "current": list.current,
        "defaultBranch": list.default_branch,
    })
}

/// The local branches of a repository, sorted, the one its checkout is on, and its default one.
pub fn list_branches(repo: &Path) -> Result<BranchList, GitError> {
    let output = git(
        repo,
        // Not `refname:short`: with a tag of the same name git gives "heads/<name>".
        &["for-each-ref", "--format=%(refname:lstrip=2)", "refs/heads"],
        None,
        &[],
    )?;
    let mut branches: Vec<String> = output
        .split('\n')
        .map(js_trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    branches.sort_by(|a, b| locale_compare(a, b));
    let current = current_branch(repo);
    let default_branch = default_branch(repo, &branches, current.as_deref());
    Ok(BranchList {
        branches,
        current,
        default_branch,
    })
}

/// The branches origin has now, as `origin/<name>`, sorted, also the ones never fetched. Asks
/// origin over the network. No `origin` remote: none.
pub fn list_remote_branches(repo: &Path) -> Result<Vec<String>, GitError> {
    if git(repo, &["remote", "get-url", "origin"], None, &[]).is_err() {
        return Ok(Vec::new());
    }
    let args = |to: &str, _: bool| ["ls-remote", "--heads", to].map(str::to_string).to_vec();
    let output = git_remote(
        repo,
        RemoteOp::Fetch,
        "origin",
        &args,
        Some(FETCH_TIMEOUT),
        &[],
    )?;
    let mut branches: Vec<String> = output
        .lines()
        .filter_map(|line| line.split('\t').nth(1))
        .filter_map(|name| js_trim(name).strip_prefix("refs/heads/"))
        .map(|name| format!("{ORIGIN_PREFIX}{name}"))
        .collect();
    branches.sort_by(|a, b| locale_compare(a, b));
    Ok(branches)
}

// The default branch of origin, then main, then master, then the checkout's branch. Reads
// origin/HEAD as the clone left it: no network.
fn default_branch(repo: &Path, branches: &[String], current: Option<&str>) -> Option<String> {
    let from_origin = origin_head_branch(repo).unwrap_or_else(|| {
        let args = [
            "symbolic-ref",
            "--quiet",
            "--short",
            "refs/remotes/origin/HEAD",
        ];
        git(repo, &args, None, &[]).ok().map(|name| {
            let name = js_trim(&name);
            name.strip_prefix("origin/").unwrap_or(name).to_string()
        })
    });
    [from_origin.as_deref(), Some("main"), Some("master")]
        .into_iter()
        .flatten()
        .find(|name| branches.iter().any(|branch| branch == name))
        .or(current)
        .map(str::to_string)
}

/// True when `branch` is a local branch.
pub fn branch_exists(repo: &Path, branch: &str) -> bool {
    let name = format!("refs/heads/{branch}");
    checked_ref(branch).is_ok()
        && git(
            repo,
            &["rev-parse", "--verify", "--quiet", &name],
            None,
            &[],
        )
        .is_ok()
}

/// Deletes the branch only when it is fully merged. Returns false when git keeps it.
pub fn delete_merged_branch(repo: &Path, branch: &str) -> bool {
    checked_ref(branch).is_ok() && git(repo, &["branch", "-d", branch], None, &[]).is_ok()
}

/// Deletes a branch, merged or not. True when it is gone, also when it never existed.
pub fn delete_branch_force(repo: &Path, branch: &str) -> bool {
    if checked_ref(branch).is_err() {
        return false;
    }
    let name = format!("refs/heads/{branch}");
    // Gone already: no process for a delete that has nothing to do.
    if ref_is_absent(repo, &name) {
        return true;
    }
    if git(repo, &["branch", "-D", branch], None, &[]).is_ok() {
        return true;
    }
    git(
        repo,
        &["rev-parse", "--verify", "--quiet", &name],
        None,
        &[],
    )
    .is_err()
}

/// Deletes a branch when origin has every commit of it, as last pushed or fetched, merged or not.
/// For a branch that GitHub merged with a squash or a rebase, which `git branch -d` keeps.
pub fn delete_pushed_branch(repo: &Path, branch: &str) -> bool {
    if checked_ref(branch).is_err() {
        return false;
    }
    let range = format!("refs/remotes/origin/{branch}..refs/heads/{branch}");
    let Ok(ahead) = git(repo, &["rev-list", "--count", &range], None, &[]) else {
        return false;
    };
    if js_trim(&ahead) != "0" {
        return false;
    }
    git(repo, &["branch", "-D", branch], None, &[]).is_ok()
}

#[cfg(test)]
#[path = "branches_tests.rs"]
mod tests;
