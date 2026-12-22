//! The routes of `packages/daemon/src/http/routes/workspaces.ts` that the app calls.

use std::collections::BTreeMap;

use hyper::Method;
use natamux_proto::tasks::task::{Task, TaskAnswer};
use natamux_proto::terminals::query::encode;
use natamux_proto::workspaces::changes::{
    BlameAnswer, ChangeScope, CommitAnswer, CommitInput, CommitMessageDraft, CommitPatch, FileDiff,
    ImageSide, RollbackInput, RollbackResult,
};
use natamux_proto::workspaces::files::{
    FileList, FileText, SavedFile, TreeEntry, TreeList, WorkspaceFile,
};
use natamux_proto::workspaces::search::{ReplaceAnswer, ReplaceRequest, SearchAnswer, SearchQuery};
use natamux_proto::workspaces::symbols::{
    DefinitionQuery, IndexState, SymbolList, UsageList, UsageQuery,
};
use natamux_proto::workspaces::viewed_files::{MarkViewedInput, ViewedFile, ViewedFileList};
use natamux_proto::workspaces::workspace::{
    ChangeEntry, ChangeList, CreateWorkspaceInput, DiffStat, DiffStatList, FanOutAnswer,
    FanOutInput, GitGraph, IgnoredFiles, NewWorkspaceInput, PreparingList, PreparingStep,
    RemoveWorkspaceAnswer,
};

use crate::config::Config;
use crate::error::ClientError;
use crate::http::{call, call_with, send, send_with_headers};

/// A task, its worktree and its agent in one step. The answer comes before the worktree is made;
/// `workspace.preparing` tells when it is.
pub async fn new_workspace(
    config: &Config,
    input: &NewWorkspaceInput,
) -> Result<Task, ClientError> {
    let answer: TaskAnswer = call_with(config, Method::POST, "/workspaces", input).await?;
    Ok(answer.task)
}

/// The worktree of a task that has none, from `base` or the repo's default branch.
pub async fn create_workspace(
    config: &Config,
    task_id: &str,
    base: Option<&str>,
) -> Result<Task, ClientError> {
    let path = format!("/tasks/{}/workspace", encode(task_id));
    let answer: TaskAnswer = match base {
        Some(base) => {
            let input = CreateWorkspaceInput {
                base: Some(base.to_string()),
                branch: None,
            };
            call_with(config, Method::POST, &path, &input).await?
        }
        // The daemon accepts no body, and refuses an empty JSON one.
        None => call(config, Method::POST, &path).await?,
    };
    Ok(answer.task)
}

/// Pushes the task's branch. Git work can take long: this call has no time limit.
pub async fn push(config: &Config, task_id: &str) -> Result<Task, ClientError> {
    let path = format!("/tasks/{}/push", encode(task_id));
    let answer: TaskAnswer = call(config, Method::POST, &path).await?;
    Ok(answer.task)
}

/// Opens a pull request for the task's branch.
pub async fn open_pull_request(config: &Config, task_id: &str) -> Result<Task, ClientError> {
    let path = format!("/tasks/{}/pull-request", encode(task_id));
    let answer: TaskAnswer = call(config, Method::POST, &path).await?;
    Ok(answer.task)
}

pub async fn remove_workspace(
    config: &Config,
    task_id: &str,
    delete_branch: bool,
    force: bool,
) -> Result<RemoveWorkspaceAnswer, ClientError> {
    let force = if force { "&force=true" } else { "" };
    let path = format!(
        "/tasks/{}/workspace?deleteBranch={delete_branch}{force}",
        encode(task_id)
    );
    call(config, Method::DELETE, &path).await
}

/// The workspaces being made, by task id, and the step each is at.
pub async fn list_preparing(
    config: &Config,
) -> Result<BTreeMap<String, PreparingStep>, ClientError> {
    let list: PreparingList = call(config, Method::GET, "/workspaces/preparing").await?;
    Ok(list.preparing)
}

/// The size of every workspace's change, by task id.
pub async fn diff_stats(config: &Config) -> Result<BTreeMap<String, DiffStat>, ClientError> {
    let list: DiffStatList = call(config, Method::GET, "/diffstats").await?;
    Ok(list.stats)
}

/// `?fresh=1` makes the daemon read git again instead of using its short cache.
fn fresh_query(fresh: bool) -> &'static str {
    if fresh { "?fresh=1" } else { "" }
}

/// The query of `scope`, after `mark` (`?` or `&`). An older daemon does not know it, so the
/// default sends nothing.
fn scope_query(scope: ChangeScope, mark: char) -> String {
    match scope {
        ChangeScope::Uncommitted => String::new(),
        ChangeScope::Branch => format!("{mark}scope={}", scope.name()),
    }
}

/// The files of `scope`: not committed, or changed by the whole branch.
pub async fn list_changes(
    config: &Config,
    task_id: &str,
    scope: ChangeScope,
    fresh: bool,
) -> Result<Vec<ChangeEntry>, ClientError> {
    let fresh = fresh_query(fresh);
    let scope = scope_query(scope, if fresh.is_empty() { '?' } else { '&' });
    let path = format!("/tasks/{}/changes{fresh}{scope}", encode(task_id));
    let list: ChangeList = call(config, Method::GET, &path).await?;
    Ok(list.changes)
}

/// What git ignores in the worktree and a removal deletes with it.
pub async fn ignored_files(config: &Config, task_id: &str) -> Result<IgnoredFiles, ClientError> {
    let path = format!("/tasks/{}/ignored-files", encode(task_id));
    call(config, Method::GET, &path).await
}

pub async fn graph(config: &Config, task_id: &str, fresh: bool) -> Result<GitGraph, ClientError> {
    let path = format!("/tasks/{}/graph{}", encode(task_id), fresh_query(fresh));
    call(config, Method::GET, &path).await
}

/// What one commit of the graph changed, as `git show` prints it.
pub async fn commit_patch(
    config: &Config,
    task_id: &str,
    hash: &str,
) -> Result<CommitPatch, ClientError> {
    let path = format!("/tasks/{}/commits/{}", encode(task_id), encode(hash));
    call(config, Method::GET, &path).await
}

/// The two texts of one changed file.
pub async fn file_diff(
    config: &Config,
    task_id: &str,
    scope: ChangeScope,
    file: &str,
) -> Result<FileDiff, ClientError> {
    let path = format!(
        "/tasks/{}/changes/file?path={}{}",
        encode(task_id),
        encode(file),
        scope_query(scope, '&')
    );
    call(config, Method::GET, &path).await
}

fn viewed_path(task_id: &str) -> String {
    format!("/tasks/{}/viewed-files", encode(task_id))
}

/// The files marked as viewed, and which of them changed since.
pub async fn viewed_files(config: &Config, task_id: &str) -> Result<Vec<ViewedFile>, ClientError> {
    let list: ViewedFileList = call(config, Method::GET, &viewed_path(task_id)).await?;
    Ok(list.files)
}

/// Marks one file as viewed, or takes its mark away. Every mark after it.
pub async fn mark_viewed(
    config: &Config,
    task_id: &str,
    input: &MarkViewedInput,
) -> Result<Vec<ViewedFile>, ClientError> {
    let path = viewed_path(task_id);
    let list: ViewedFileList = call_with(config, Method::PUT, &path, input).await?;
    Ok(list.files)
}

/// The raw bytes of one side of a changed image. 413: too large, 404: that side does not exist.
pub async fn file_image(
    config: &Config,
    task_id: &str,
    scope: ChangeScope,
    file: &str,
    side: ImageSide,
) -> Result<Vec<u8>, ClientError> {
    let path = format!(
        "/tasks/{}/changes/image?path={}&side={}{}",
        encode(task_id),
        encode(file),
        side.name(),
        scope_query(scope, '&')
    );
    Ok(send(config, Method::GET, &path, None).await?.to_vec())
}

/// Who last changed each line of `file`: the working tree, or the commit `scope` compares with
/// (`Original`).
pub async fn blame(
    config: &Config,
    task_id: &str,
    scope: ChangeScope,
    file: &str,
    side: ImageSide,
) -> Result<BlameAnswer, ClientError> {
    let path = format!(
        "/tasks/{}/blame?path={}&side={}{}",
        encode(task_id),
        encode(file),
        side.name(),
        scope_query(scope, '&')
    );
    call(config, Method::GET, &path).await
}

/// Commits every change. Git work can take long: this call has no time limit.
pub async fn commit(
    config: &Config,
    task_id: &str,
    input: &CommitInput,
) -> Result<CommitAnswer, ClientError> {
    let path = format!("/tasks/{}/commit", encode(task_id));
    call_with(config, Method::POST, &path, input).await
}

/// Asks for a commit message. The daemon waits up to 60 s for the agent, so this is a write call
/// (no client limit).
pub async fn commit_message(
    config: &Config,
    task_id: &str,
) -> Result<CommitMessageDraft, ClientError> {
    let path = format!("/tasks/{}/commit-message", encode(task_id));
    call(config, Method::POST, &path).await
}

pub async fn rollback(
    config: &Config,
    task_id: &str,
    input: &RollbackInput,
) -> Result<RollbackResult, ClientError> {
    let path = format!("/tasks/{}/rollback", encode(task_id));
    call_with(config, Method::POST, &path, input).await
}

/// Puts back what the last rollback of the task took.
pub async fn undo_rollback(config: &Config, task_id: &str) -> Result<RollbackResult, ClientError> {
    let path = format!("/tasks/{}/rollback/undo", encode(task_id));
    call(config, Method::POST, &path).await
}

/// Makes `input.count` copies of the task, to let several agents try the same work.
pub async fn fan_out(
    config: &Config,
    task_id: &str,
    input: &FanOutInput,
) -> Result<Vec<Task>, ClientError> {
    let path = format!("/tasks/{}/fan-out", encode(task_id));
    let answer: FanOutAnswer = call_with(config, Method::POST, &path, input).await?;
    Ok(answer.tasks)
}

/// Asks GitHub for the pull request's state and checks now.
pub async fn refresh_pull_request(config: &Config, task_id: &str) -> Result<Task, ClientError> {
    let path = format!("/tasks/{}/pull-request/refresh", encode(task_id));
    let answer: TaskAnswer = call(config, Method::POST, &path).await?;
    Ok(answer.task)
}

/// One folder of the worktree; the root is the empty path.
pub async fn list_folder(
    config: &Config,
    task_id: &str,
    folder: &str,
) -> Result<Vec<TreeEntry>, ClientError> {
    let path = format!("/tasks/{}/tree?path={}", encode(task_id), encode(folder));
    let list: TreeList = call(config, Method::GET, &path).await?;
    Ok(list.entries)
}

/// Every file of the worktree that git tracks or would add, sorted.
pub async fn list_files(config: &Config, task_id: &str) -> Result<FileList, ClientError> {
    let path = format!("/tasks/{}/tree/files", encode(task_id));
    call(config, Method::GET, &path).await
}

/// The matches of a term in the files of the worktree.
pub async fn search_files(
    config: &Config,
    task_id: &str,
    query: &SearchQuery,
) -> Result<SearchAnswer, ClientError> {
    let path = format!("/tasks/{}/search", encode(task_id));
    call_with(config, Method::POST, &path, query).await
}

/// Replaces matches in files. Each file has the version that was searched.
pub async fn replace_in_files(
    config: &Config,
    task_id: &str,
    request: &ReplaceRequest,
) -> Result<ReplaceAnswer, ClientError> {
    let path = format!("/tasks/{}/replace", encode(task_id));
    call_with(config, Method::POST, &path, request).await
}

/// `GET /tasks/:id/symbols/definitions`.
pub async fn definitions(
    config: &Config,
    task_id: &str,
    query: &DefinitionQuery,
) -> Result<SymbolList, ClientError> {
    let mut path = format!(
        "/tasks/{}/symbols/definitions?name={}&want={}&from={}&types={}",
        encode(task_id),
        encode(&query.name),
        encode(&query.want),
        encode(&query.from),
        encode(&query.types),
    );
    for (key, value) in [
        ("class", &query.class),
        ("selfClass", &query.self_class),
        ("callClass", &query.call_class),
        ("callName", &query.call_name),
        ("propClass", &query.prop_class),
        ("propName", &query.prop_name),
    ] {
        if let Some(value) = value {
            path.push_str(&format!("&{key}={}", encode(value)));
        }
    }
    if query.with_line {
        path.push_str("&withLine=true");
    }
    call(config, Method::GET, &path).await
}

/// `GET /tasks/:id/symbols/usages`: one page of the usages of a name.
pub async fn usages(
    config: &Config,
    task_id: &str,
    query: &UsageQuery,
) -> Result<UsageList, ClientError> {
    let mut path = format!(
        "/tasks/{}/symbols/usages?name={}&kind={}&path={}&row={}&column={}&after={}&types={}",
        encode(task_id),
        encode(&query.name),
        encode(&query.kind),
        encode(&query.path),
        query.row,
        query.column,
        encode(&query.after),
        encode(&query.types),
    );
    if let Some(class) = &query.class {
        path.push_str(&format!("&class={}", encode(class)));
    }
    call(config, Method::GET, &path).await
}

/// `GET /tasks/:id/symbols`: up to 200 definitions by a fuzzy name.
pub async fn symbols(
    config: &Config,
    task_id: &str,
    query: &str,
    types: &str,
) -> Result<SymbolList, ClientError> {
    let path = format!(
        "/tasks/{}/symbols?query={}&types={}",
        encode(task_id),
        encode(query),
        encode(types)
    );
    call(config, Method::GET, &path).await
}

pub async fn symbol_state(config: &Config, task_id: &str) -> Result<IndexState, ClientError> {
    let path = format!("/tasks/{}/symbols/state", encode(task_id));
    call(config, Method::GET, &path).await
}

/// Sends the app's custom extensions (`phpx:PHP,inc:PHP`): the daemon builds the code index
/// with them at once, not at the first lookup.
pub async fn set_symbol_types(config: &Config, types: &str) -> Result<(), ClientError> {
    let path = format!("/symbols/types?types={}", encode(types));
    call::<serde_json::Value>(config, Method::PUT, &path)
        .await
        .map(|_| ())
}

/// Sends the switch of the code index (Settings > Editor). Off: the daemon drops its indexes
/// from memory and builds none.
pub async fn set_symbol_index(config: &Config, on: bool) -> Result<(), ClientError> {
    let path = format!("/symbols/enabled?on={on}");
    call::<serde_json::Value>(config, Method::PUT, &path)
        .await
        .map(|_| ())
}

/// A file of the worktree. 409: the path leaves the worktree (`OutsideWorkspaceError`), 404: no
/// such file.
pub async fn read_workspace_file(
    config: &Config,
    task_id: &str,
    file: &str,
) -> Result<WorkspaceFile, ClientError> {
    let path = format!("/tasks/{}/file?path={}", encode(task_id), encode(file));
    call(config, Method::GET, &path).await
}

/// Saves a file. `version`: the one `read_workspace_file` gave; 409 when the file changed since.
pub async fn write_workspace_file(
    config: &Config,
    task_id: &str,
    file: &str,
    text: &str,
    version: &str,
) -> Result<SavedFile, ClientError> {
    let path = format!("/tasks/{}/file?path={}", encode(task_id), encode(file));
    let body = serde_json::to_vec(&FileText {
        text: text.to_string(),
    })
    .map_err(|error| ClientError::BadAnswer(error.to_string()))?;
    let answer = send_with_headers(
        config,
        Method::PUT,
        &path,
        &[("if-match", version)],
        Some(body),
    )
    .await?;
    serde_json::from_slice(&answer).map_err(|error| ClientError::BadAnswer(error.to_string()))
}
