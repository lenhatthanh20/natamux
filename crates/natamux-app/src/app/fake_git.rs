//! The fake's git of screen 4: the files of a workspace with their two texts, the graph, and the
//! daemon's writes on them (commit, draft a message, rollback with its undo, comment for the
//! agent). Each write changes the fake data and sends `WorkspaceChanged`, as the daemon does.
//! The data is `fake_git.json`.

use std::collections::BTreeMap;

use natamux_client::{ClientError, DashboardEvent};
use natamux_proto::projects::repo::RemoteBranchList;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::workspaces::changes::{
    BlameAnswer, BlameCommit, BlameRun, COMMIT_SUBJECT_MAX, ChangeScope, ChangeStatus,
    CommitAnswer, CommitMessageDraft, CommitPatch, DraftSource, FileDiff, ImageSide,
    RollbackResult, image_type_of,
};
use natamux_proto::workspaces::workspace::{ChangeEntry, GitGraph, GraphCommit, PushStatus};
use serde_json::{Value, json};

use super::{Answer, Data, FakeDaemon, NOW, not_found};

const SEED: &str = include_str!("fake_git.json");
/// The working-tree side of the seeded `public/banner.png`.
const BANNER: &[u8] = include_bytes!("../../assets/fake/banner.png");
const BANNER_PATH: &str = "public/banner.png";
/// The terminal the daemon pastes a comment into, and the commit author of the fake.
const MAIN_TERMINAL: &str = "1";
const AUTHOR: &str = "Natamux e2e";

/// The two texts of each changed file, the files that commits of the branch changed, and the one
/// rollback that can be undone, per task.
#[derive(Default)]
pub(super) struct GitState {
    files: BTreeMap<String, Vec<FileDiff>>,
    committed: BTreeMap<String, Vec<ChangeEntry>>,
    undo: BTreeMap<String, Vec<ChangeEntry>>,
    reviews: review::ReviewState,
    /// The marked paths of each task, with the content they had.
    viewed: BTreeMap<String, BTreeMap<String, String>>,
}

fn status(code: u16, message: String) -> ClientError {
    ClientError::Status {
        status: code,
        message,
    }
}

impl Data {
    /// As the daemon: the task works in the project folder, one open task at a time.
    pub(super) fn use_main_checkout(&self, task: &mut Task) -> Answer<()> {
        let busy = self.tasks.iter().find(|other| {
            other.main_checkout == Some(true)
                && other.workspace.is_some()
                && other.repo == task.repo
                && !other.state.is_finished()
        });
        if let Some(busy) = busy {
            let message = format!("{} already works in the main checkout", busy.id);
            return Err(status(409, message));
        }
        let repo = self
            .repos
            .iter()
            .find(|repo| task.repo.as_ref() == Some(&repo.id));
        task.workspace = repo.map(|repo| repo.path.clone());
        task.branch = Some("main".into());
        task.main_checkout = Some(true);
        Ok(())
    }

    /// Adds the changes, graph and file texts of screen 4 to the seed.
    pub(super) fn add_git_seed(&mut self) {
        let seed: Value = serde_json::from_str(SEED).unwrap_or(Value::Null);
        let changes: BTreeMap<String, Vec<ChangeEntry>> = part!(seed, "changes");
        self.changes.extend(changes);
        let graphs: BTreeMap<String, GitGraph> = part!(seed, "graphs");
        self.graphs.extend(graphs);
        self.git.files = part!(seed, "files");
        self.git.committed = part!(seed, "committed");
        self.add_review_seed(&seed);
    }

    fn change(&self, task_id: &str, path: &str) -> Answer<&ChangeEntry> {
        let list = self.changes.get(task_id);
        let found = list.and_then(|list| list.iter().find(|entry| entry.path == path));
        found.ok_or_else(|| status(404, format!("{path} is not changed in {task_id}")))
    }

    /// A file of the list of `scope`: the whole branch has the committed ones too.
    fn change_in(&self, task_id: &str, scope: ChangeScope, path: &str) -> Answer<&ChangeEntry> {
        let found = self.change(task_id, path);
        if scope == ChangeScope::Uncommitted || found.is_ok() {
            return found;
        }
        let mut committed = self.git.committed.get(task_id).into_iter().flatten();
        committed.find(|entry| entry.path == path).map_or(found, Ok)
    }

    fn changed(&self, task_id: &str) -> &[ChangeEntry] {
        self.changes.get(task_id).map_or(&[], Vec::as_slice)
    }

    /// `StageRunner.agentRuns` for Terminal 1: an agent there that is not restoring or done.
    fn agent_runs(&self, task_id: &str) -> bool {
        let Some(list) = self.terminals.get(task_id) else {
            return false;
        };
        let done = list
            .lanes
            .get(MAIN_TERMINAL)
            .is_some_and(|lane| lane.state == Some(TaskState::Done));
        list.agents.iter().any(|name| name == MAIN_TERMINAL)
            && !list.restoring.contains_key(MAIN_TERMINAL)
            && !done
    }

    fn workspace_changed(&mut self, task_id: &str) {
        self.send(DashboardEvent::WorkspaceChanged {
            task_id: task_id.into(),
        });
    }

    /// Stores a person's event of the task and moves its `updatedAt`, as the daemon's records do.
    fn touch(&mut self, task_id: &str, kind: &str, payload: Value) -> Answer<Task> {
        self.record(task_id, "human", kind, payload);
        let task = self.task_mut(task_id)?;
        task.updated_at = NOW.into();
        let task = task.clone();
        self.tasks_changed();
        Ok(task)
    }
}

/// A new commit on top of the graph: the branch ref moves to it, and the counts follow.
fn add_commit(graph: &mut GitGraph, subject: String) -> String {
    let hash = format!("{:07x}", 0xc0de000 + graph.commits.len());
    let branch = graph.branch.clone();
    if let Some(branch) = &branch {
        for commit in &mut graph.commits {
            commit.refs.retain(|name| name != branch);
        }
    }
    graph.commits.insert(
        0,
        GraphCommit {
            hash: hash.clone(),
            parents: Some(graph.head.clone())
                .filter(|head| !head.is_empty())
                .into_iter()
                .collect(),
            author: AUTHOR.into(),
            date: NOW.into(),
            subject,
            refs: branch.into_iter().collect(),
            on_branch: true,
        },
    );
    graph.head = hash.clone();
    graph.ahead = Some(graph.ahead.unwrap_or(0) + 1);
    if let Some(PushStatus::New { unpushed } | PushStatus::Tracked { unpushed, .. }) =
        &mut graph.push
    {
        *unpushed += 1;
    }
    hash
}

impl FakeDaemon {
    /// Origin has the seeded local branches and two that were never fetched.
    pub fn list_remote_branches(&self, _repo: &str) -> Answer<RemoteBranchList> {
        let names = [
            "origin/dev",
            "origin/main",
            "origin/natamux/t-0146-rust-migration-phase-3",
            "origin/release/1.0",
            "origin/spike/gpui-list",
        ];
        Ok(RemoteBranchList {
            branches: names.map(String::from).to_vec(),
        })
    }

    /// A changed file of a `--shot` state that only that state shows, with its two texts.
    pub fn put_change(&self, task_id: &str, diff: FileDiff) {
        let entry = ChangeEntry {
            path: diff.path.clone(),
            status: diff.status,
            original_path: None,
            added: None,
            removed: None,
        };
        let mut data = self.data();
        data.changes.entry(task_id.into()).or_default().push(entry);
        data.git.files.entry(task_id.into()).or_default().push(diff);
    }

    /// `count` more changed files of the bench's Changes list flow, 40 folders, each with a
    /// one-line text change. Only that flow calls it, so the other flows keep their lists.
    pub fn put_many_changes(&self, task_id: &str, count: usize) {
        let mut guard = self.data();
        let data = &mut *guard;
        let list = data.changes.entry(task_id.into()).or_default();
        let files = data.git.files.entry(task_id.into()).or_default();
        for n in 0..count {
            let path = format!("bench/many/d{:02}/file{n}.ts", n % 40);
            list.push(ChangeEntry {
                path: path.clone(),
                status: ChangeStatus::Modified,
                original_path: None,
                added: Some(1),
                removed: Some(1),
            });
            files.push(FileDiff {
                path,
                status: ChangeStatus::Modified,
                original: Some(format!("export const a{n} = 1;\n")),
                modified: Some(format!("export const a{n} = 2;\n")),
                binary: false,
                too_large: false,
                content_id: None,
            });
        }
    }

    /// `count` more changed files of the bench's 20,000-file Changes flows, in 200 folders (so the
    /// tree has long folders too), each with a one-line text change. No other flow calls it.
    pub fn put_vast_changes(&self, task_id: &str, count: usize) {
        let mut guard = self.data();
        let data = &mut *guard;
        let list = data.changes.entry(task_id.into()).or_default();
        let files = data.git.files.entry(task_id.into()).or_default();
        list.reserve(count);
        files.reserve(count);
        for n in 0..count {
            let path = format!("bench/vast/d{:03}/file{n}.ts", n % 200);
            list.push(ChangeEntry {
                path: path.clone(),
                status: ChangeStatus::Modified,
                original_path: None,
                added: Some(1),
                removed: Some(1),
            });
            files.push(FileDiff {
                path,
                status: ChangeStatus::Modified,
                original: Some(format!("export const a{n} = 1;\n")),
                modified: Some(format!("export const a{n} = 2;\n")),
                binary: false,
                too_large: false,
                content_id: None,
            });
        }
    }

    /// The agent rewrites line `line` (0-based) of the working-tree text of a changed file, and
    /// the daemon tells the workspace changed. The shown diff then reads the file again.
    pub fn edit_change_line(&self, task_id: &str, path: &str, line: usize, text: &str) {
        let mut data = self.data();
        let files = data.git.files.get_mut(task_id);
        let diff = files.and_then(|files| files.iter_mut().find(|file| file.path == path));
        let Some(modified) = diff.and_then(|diff| diff.modified.as_mut()) else {
            return;
        };
        let mut lines: Vec<&str> = modified.split('\n').collect();
        if let Some(slot) = lines.get_mut(line) {
            *slot = text;
        }
        let joined = lines.join("\n");
        *modified = joined;
        data.workspace_changed(task_id);
    }

    /// The files of `scope`, sorted by path when it is the whole branch.
    pub fn list_changes_in(&self, task_id: &str, scope: ChangeScope) -> Answer<Vec<ChangeEntry>> {
        let mut list = self.list_changes(task_id, false)?;
        if scope == ChangeScope::Branch {
            let committed = self.data().git.committed.get(task_id).cloned();
            let mut committed = committed.unwrap_or_default();
            committed.retain(|old| !list.iter().any(|entry| entry.path == old.path));
            list.append(&mut committed);
            list.sort_by(|a, b| a.path.cmp(&b.path));
        }
        Ok(list)
    }

    pub fn file_diff(&self, task_id: &str, path: &str) -> Answer<FileDiff> {
        self.file_diff_in(task_id, ChangeScope::Uncommitted, path)
    }

    pub fn file_diff_in(&self, task_id: &str, scope: ChangeScope, path: &str) -> Answer<FileDiff> {
        let data = self.data();
        let entry = data.change_in(task_id, scope, path)?;
        let saved = data.git.files.get(task_id);
        let saved = saved.and_then(|files| files.iter().find(|file| file.path == path));
        let mut diff = saved.cloned().unwrap_or(FileDiff {
            path: path.into(),
            status: entry.status,
            original: None,
            modified: None,
            binary: false,
            too_large: false,
            content_id: None,
        });
        diff.status = entry.status;
        diff.content_id = Some(viewed::content_id(diff.modified.as_deref()));
        Ok(diff)
    }

    /// A made-up patch under the subject of the commit.
    pub fn commit_patch(&self, task_id: &str, hash: &str) -> Answer<CommitPatch> {
        let data = self.data();
        let graph = data.graphs.get(task_id);
        let commit = graph.and_then(|graph| graph.commits.iter().find(|each| each.hash == hash));
        let commit = commit.ok_or_else(|| not_found("Commit", hash))?;
        Ok(CommitPatch {
            patch: format!(
                "commit {hash}\nAuthor: {}\n\n    {}\n\ndiff --git a/a.txt b/a.txt\n\
                 --- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-old\n+new\n",
                commit.author, commit.subject
            ),
            truncated: false,
        })
    }

    /// Two made-up commits: the first 3 lines from one, the rest from the other. A new file is
    /// not tracked. Lines past the end of the file are not shown, so one answer fits every file.
    pub fn blame(&self, task_id: &str, path: &str, _side: ImageSide) -> Answer<BlameAnswer> {
        let data = self.data();
        let status = data.change(task_id, path).ok().map(|entry| entry.status);
        if matches!(status, Some(ChangeStatus::Added | ChangeStatus::Untracked)) {
            return Ok(BlameAnswer {
                path: path.into(),
                ..BlameAnswer::default()
            });
        }
        let commit = |sha: char, author: &str, time: i64, summary: &str| BlameCommit {
            sha: sha.to_string().repeat(40),
            author: author.into(),
            time,
            tz_offset: 0,
            summary: summary.into(),
        };
        let run = |start, count, commit| BlameRun {
            start,
            count,
            commit,
        };
        Ok(BlameAnswer {
            path: path.into(),
            tracked: true,
            commits: vec![
                commit('a', AUTHOR, 1_760_000_000, "Add the first version"),
                commit('b', "Sam Doe", 1_761_500_000, "Clamp the coupon"),
            ],
            runs: vec![run(0, 3, 0), run(3, 100_000, 1)],
        })
    }

    pub fn file_image(
        &self,
        task_id: &str,
        scope: ChangeScope,
        path: &str,
        side: ImageSide,
    ) -> Answer<Vec<u8>> {
        if image_type_of(path).is_none() {
            return Err(status(400, format!("{path} is not an image")));
        }
        let status_now = self.data().change_in(task_id, scope, path)?.status;
        let gone = match side {
            ImageSide::Original => {
                matches!(status_now, ChangeStatus::Added | ChangeStatus::Untracked)
            }
            ImageSide::Modified => status_now == ChangeStatus::Deleted,
        };
        if gone || path != BANNER_PATH {
            return Err(status(404, format!("{path} has no {} image", side.name())));
        }
        Ok(BANNER.to_vec())
    }

    pub fn commit(&self, task_id: &str, message: String) -> Answer<CommitAnswer> {
        let mut data = self.data();
        data.task_mut(task_id)?;
        if data.changed(task_id).is_empty() {
            return Err(status(
                409,
                "There is nothing to commit. The workspace matches its last commit.".into(),
            ));
        }
        let done = data.changes.insert(task_id.into(), Vec::new());
        let mut done = done.unwrap_or_default();
        for entry in &mut done {
            if entry.status == ChangeStatus::Untracked {
                entry.status = ChangeStatus::Added;
            }
        }
        let committed = data.git.committed.entry(task_id.into()).or_default();
        committed.retain(|old| !done.iter().any(|entry| entry.path == old.path));
        committed.append(&mut done);
        data.git.undo.remove(task_id);
        let subject = message
            .lines()
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();
        let graph = data.graphs.entry(task_id.into()).or_default();
        let hash = add_commit(graph, subject.clone());
        let task = data.touch(
            task_id,
            "git.committed",
            json!({ "hash": hash, "subject": subject }),
        )?;
        data.workspace_changed(task_id);
        Ok(CommitAnswer { task, hash })
    }

    /// What the daemon makes when the agent cannot: the title and the files.
    pub fn commit_message(&self, task_id: &str) -> Answer<CommitMessageDraft> {
        let mut data = self.data();
        let task = data.task_mut(task_id)?.clone();
        if data.changed(task_id).is_empty() {
            return Err(status(409, "There is nothing to commit.".into()));
        }
        let subject: String = task.title.chars().take(COMMIT_SUBJECT_MAX).collect();
        let files: Vec<String> = data
            .changed(task_id)
            .iter()
            .map(|entry| format!("- {}", entry.path))
            .collect();
        Ok(CommitMessageDraft {
            message: format!("{subject}\n\n{}", files.join("\n")),
            source: DraftSource::Agent,
            agent: task.agent.unwrap_or_else(|| "claude-code".into()),
            reason: None,
        })
    }

    pub fn rollback(&self, task_id: &str, paths: Vec<String>) -> Answer<RollbackResult> {
        let mut data = self.data();
        data.task_mut(task_id)?;
        for path in &paths {
            if data.change(task_id, path)?.status == ChangeStatus::Conflict {
                return Err(status(
                    409,
                    format!("{path} has a conflict. Resolve it first"),
                ));
            }
        }
        let list = data.changes.entry(task_id.into()).or_default();
        let (removed, kept): (Vec<_>, Vec<_>) = std::mem::take(list)
            .into_iter()
            .partition(|entry| paths.contains(&entry.path));
        *list = kept;
        let files = removed.len() as u64;
        data.git.undo.insert(task_id.into(), removed);
        data.workspace_changed(task_id);
        Ok(RollbackResult { files })
    }

    pub fn undo_rollback(&self, task_id: &str) -> Answer<RollbackResult> {
        let mut data = self.data();
        data.task_mut(task_id)?;
        let Some(back) = data.git.undo.remove(task_id) else {
            return Err(status(409, "Nothing to undo.".into()));
        };
        let files = back.len() as u64;
        let list = data.changes.entry(task_id.into()).or_default();
        list.extend(back);
        list.sort_by(|a, b| a.path.cmp(&b.path));
        data.workspace_changed(task_id);
        Ok(RollbackResult { files })
    }

    pub fn send_to_agent(&self, task_id: &str, text: String) -> Answer<Task> {
        let mut data = self.data();
        data.task_mut(task_id)?;
        if !data.agent_runs(task_id) {
            return Err(status(
                409,
                format!("No agent runs in the terminal of {task_id}. Start the agent first"),
            ));
        }
        data.touch(task_id, "review.commented", json!({ "text": text }))
    }
}

#[path = "fake_review.rs"]
mod review;

#[path = "fake_viewed.rs"]
mod viewed;

#[cfg(test)]
#[path = "fake_git_tests.rs"]
mod tests;
