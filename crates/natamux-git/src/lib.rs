//! The git and GitHub CLI calls of the Rust daemon (L1), and the text work around them: ports of
//! `packages/daemon/src/git/*`. git and gh run as child processes (`std::process`), never through
//! a library. Everything here is blocking: callers run it on their own threads, never on the
//! HTTP reactor or the terminal output path.

pub mod blame;
pub mod branch_changes;
pub mod branches;
pub mod changes;
pub mod ci_snapshot;
pub mod commit_drafter;
pub mod commit_push;
pub mod diff_stat;
pub mod egress;
pub mod exec;
pub mod file_diff;
pub mod gh;
pub mod gh_egress;
pub mod graph;
pub mod ignored;
pub mod merge;
mod numstat;
pub mod offline;
pub mod process;
mod pull_request_status;
pub mod ref_files;
pub mod repair;
pub mod rollback;
pub mod show;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
pub mod tracked;
pub mod worktrees;

pub use tracked::tracked_paths;
