//! The git calls of the Changes and History tabs (screen 4), from the daemon or the fake.

use natamux_client::Answer;
use natamux_proto::tasks::task::Task;
use natamux_proto::workspaces::changes::{
    BlameAnswer, ChangeScope, CommitAnswer, CommitMessageDraft, CommitPatch, FileDiff, ImageSide,
    RollbackResult,
};
use natamux_proto::workspaces::review_comments::{
    CommentSide, CommentState, ReviewComment, SendReviewAnswer,
};
use natamux_proto::workspaces::viewed_files::ViewedFile;
use natamux_proto::workspaces::workspace::{ChangeEntry, GitGraph, IgnoredFiles};

use super::Source;

impl Source {
    /// The files of `scope`; `fresh` skips the daemon's 5 s cache (Refresh).
    pub fn read_changes(
        &self,
        task_id: &str,
        scope: ChangeScope,
        fresh: bool,
    ) -> Answer<Vec<ChangeEntry>> {
        self.ask(
            |c| c.list_changes(task_id, scope, fresh),
            |f| f.list_changes_in(task_id, scope),
        )
    }

    /// What git ignores in the task's worktree and a removal deletes with it.
    pub fn ignored_files(&self, task_id: &str) -> Answer<IgnoredFiles> {
        self.ask(|c| c.ignored_files(task_id), |f| f.ignored_files(task_id))
    }

    /// `ignored_files` of each of `ids`, read at once. None: it could not be read.
    pub fn ignored_files_of(
        &self,
        ids: &[String],
    ) -> impl Future<Output = Vec<(String, Option<IgnoredFiles>)>> + use<> {
        let reads: Vec<_> = ids
            .iter()
            .map(|id| {
                let (id, read) = (id.clone(), self.ignored_files(id));
                async move { (id, read.await.ok()) }
            })
            .collect();
        futures::future::join_all(reads)
    }

    pub fn read_graph(&self, task_id: &str, fresh: bool) -> Answer<GitGraph> {
        self.ask(|c| c.graph(task_id, fresh), |f| f.graph(task_id, fresh))
    }

    /// What one commit of the graph changed.
    pub fn commit_patch(&self, task_id: &str, hash: &str) -> Answer<CommitPatch> {
        self.ask(
            |c| c.commit_patch(task_id, hash),
            |f| f.commit_patch(task_id, hash),
        )
    }

    pub fn file_diff(&self, task_id: &str, scope: ChangeScope, path: &str) -> Answer<FileDiff> {
        self.ask(
            |c| c.file_diff(task_id, scope, path),
            |f| f.file_diff_in(task_id, scope, path),
        )
    }

    pub fn viewed_files(&self, task_id: &str) -> Answer<Vec<ViewedFile>> {
        self.ask(|c| c.viewed_files(task_id), |f| f.viewed_files(task_id))
    }

    pub fn mark_viewed(
        &self,
        task_id: &str,
        path: &str,
        seen: Option<String>,
    ) -> Answer<Vec<ViewedFile>> {
        let fake = seen.clone();
        self.ask(
            |c| c.mark_viewed(task_id, path, seen),
            |f| f.mark_viewed(task_id, path, fake),
        )
    }

    pub fn file_image(
        &self,
        task_id: &str,
        scope: ChangeScope,
        path: &str,
        side: ImageSide,
    ) -> Answer<Vec<u8>> {
        self.ask(
            |c| c.file_image(task_id, scope, path, side),
            |f| f.file_image(task_id, scope, path, side),
        )
    }

    pub fn blame(
        &self,
        task_id: &str,
        scope: ChangeScope,
        path: &str,
        side: ImageSide,
    ) -> Answer<BlameAnswer> {
        self.ask(
            |c| c.blame(task_id, scope, path, side),
            |f| f.blame(task_id, path, side),
        )
    }

    pub fn commit(&self, task_id: &str, message: String) -> Answer<CommitAnswer> {
        let fake = message.clone();
        self.ask(|c| c.commit(task_id, message), |f| f.commit(task_id, fake))
    }

    pub fn commit_message(&self, task_id: &str) -> Answer<CommitMessageDraft> {
        self.ask(|c| c.commit_message(task_id), |f| f.commit_message(task_id))
    }

    pub fn rollback(&self, task_id: &str, paths: Vec<String>) -> Answer<RollbackResult> {
        let fake = paths.clone();
        self.ask(
            |c| c.rollback(task_id, paths),
            |f| f.rollback(task_id, fake),
        )
    }

    pub fn undo_rollback(&self, task_id: &str) -> Answer<RollbackResult> {
        self.ask(|c| c.undo_rollback(task_id), |f| f.undo_rollback(task_id))
    }

    pub fn send_to_agent(&self, task_id: &str, text: String) -> Answer<Task> {
        let fake = text.clone();
        self.ask(
            |c| c.send_to_agent(task_id, text),
            |f| f.send_to_agent(task_id, fake),
        )
    }

    pub fn review_comments(&self, task_id: &str) -> Answer<Vec<ReviewComment>> {
        self.ask(
            |c| c.review_comments(task_id),
            |f| f.review_comments(task_id),
        )
    }

    pub fn add_review_comment(
        &self,
        task_id: &str,
        path: &str,
        side: CommentSide,
        lines: (u32, u32),
        body: String,
    ) -> Answer<ReviewComment> {
        let fake = body.clone();
        self.ask(
            |c| c.add_review_comment(task_id, path, side, lines, body),
            |f| f.add_review_comment(task_id, path, side, lines, fake),
        )
    }

    pub fn update_review_comment(
        &self,
        task_id: &str,
        id: &str,
        body: Option<String>,
        state: Option<CommentState>,
    ) -> Answer<ReviewComment> {
        let fake = body.clone();
        self.ask(
            |c| c.update_review_comment(task_id, id, body, state),
            |f| f.update_review_comment(task_id, id, fake, state),
        )
    }

    pub fn delete_review_comment(&self, task_id: &str, id: &str) -> Answer<()> {
        self.ask(
            |c| c.delete_review_comment(task_id, id),
            |f| f.delete_review_comment(task_id, id),
        )
    }

    pub fn send_review_comments(&self, task_id: &str) -> Answer<SendReviewAnswer> {
        self.ask(
            |c| c.send_review_comments(task_id),
            |f| f.send_review_comments(task_id),
        )
    }

    pub fn send_back_with_comments(
        &self,
        task_id: &str,
        to: String,
        reason: Option<String>,
    ) -> Answer<SendReviewAnswer> {
        let fake = (to.clone(), reason.clone());
        self.ask(
            |c| c.send_back_with_comments(task_id, to, reason),
            |f| f.send_back_with_comments(task_id, fake.0, fake.1),
        )
    }
}
