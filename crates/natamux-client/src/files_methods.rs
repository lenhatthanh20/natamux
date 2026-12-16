//! The `Client` calls of the Files tab, the editor tab and the Docs tab.

use natamux_proto::stages::actions::StageFileText;
use natamux_proto::tasks::attachments::Attachment;
use natamux_proto::workspaces::files::{FileList, SavedFile, TreeEntry, WorkspaceFile};
use natamux_proto::workspaces::search::{ReplaceAnswer, ReplaceRequest, SearchAnswer, SearchQuery};
use natamux_proto::workspaces::symbols::{
    DefinitionQuery, IndexState, SymbolList, UsageList, UsageQuery,
};

use crate::{Answer, Client, stages, tasks, workspaces};

impl Client {
    /// One folder of the worktree; the root is the empty path.
    pub fn list_folder(&self, task_id: &str, folder: &str) -> Answer<Vec<TreeEntry>> {
        let (task_id, folder) = (task_id.to_string(), folder.to_string());
        self.with_config(move |config| async move {
            workspaces::api::list_folder(&config, &task_id, &folder).await
        })
    }

    /// Every file of the worktree that git tracks or would add.
    pub fn list_files(&self, task_id: &str) -> Answer<FileList> {
        let task_id = task_id.to_string();
        self.with_config(move |config| async move {
            workspaces::api::list_files(&config, &task_id).await
        })
    }

    /// The matching lines of the files of the worktree.
    pub fn search_files(&self, task_id: &str, query: SearchQuery) -> Answer<SearchAnswer> {
        let task_id = task_id.to_string();
        self.with_config(move |config| async move {
            workspaces::api::search_files(&config, &task_id, &query).await
        })
    }

    /// Replaces matches in files; a file that changed since the search is skipped.
    pub fn replace_in_files(
        &self,
        task_id: &str,
        request: ReplaceRequest,
    ) -> Answer<ReplaceAnswer> {
        let task_id = task_id.to_string();
        self.with_config(move |config| async move {
            workspaces::api::replace_in_files(&config, &task_id, &request).await
        })
    }

    /// Where a name is defined, from the code index of the worktree. The daemon waits while the
    /// index of the worktree builds.
    pub fn definitions(&self, task_id: &str, query: DefinitionQuery) -> Answer<SymbolList> {
        let task_id = task_id.to_string();
        self.with_config(move |config| async move {
            workspaces::api::definitions(&config, &task_id, &query).await
        })
    }

    /// One page of the usages of a name, from the code index and the files of the worktree.
    pub fn usages(&self, task_id: &str, query: UsageQuery) -> Answer<UsageList> {
        let task_id = task_id.to_string();
        self.with_config(move |config| async move {
            workspaces::api::usages(&config, &task_id, &query).await
        })
    }

    /// The definitions whose name fuzzy-matches `query`. `types`: `ext:Language,…`.
    pub fn symbols(&self, task_id: &str, query: &str, types: &str) -> Answer<SymbolList> {
        let (task_id, query, types) = (task_id.to_string(), query.to_string(), types.to_string());
        self.with_config(move |config| async move {
            workspaces::api::symbols(&config, &task_id, &query, &types).await
        })
    }

    /// How far the code index of the worktree is. Never waits.
    pub fn symbol_state(&self, task_id: &str) -> Answer<IndexState> {
        let task_id = task_id.to_string();
        self.with_config(move |config| async move {
            workspaces::api::symbol_state(&config, &task_id).await
        })
    }

    /// The app's custom extensions, for the code index of every project.
    pub fn set_symbol_types(&self, types: &str) -> Answer<()> {
        let types = types.to_string();
        self.with_config(move |config| async move {
            workspaces::api::set_symbol_types(&config, &types).await
        })
    }

    /// The switch of the code index.
    pub fn set_symbol_index(&self, on: bool) -> Answer<()> {
        self.with_config(move |config| async move {
            workspaces::api::set_symbol_index(&config, on).await
        })
    }

    pub fn read_workspace_file(&self, task_id: &str, path: &str) -> Answer<WorkspaceFile> {
        let (task_id, path) = (task_id.to_string(), path.to_string());
        self.with_config(move |config| async move {
            workspaces::api::read_workspace_file(&config, &task_id, &path).await
        })
    }

    /// `version`: from `read_workspace_file`; the daemon answers 409 when the file changed since.
    pub fn write_workspace_file(
        &self,
        task_id: &str,
        path: &str,
        text: String,
        version: String,
    ) -> Answer<SavedFile> {
        let (task_id, path) = (task_id.to_string(), path.to_string());
        self.with_config(move |config| async move {
            workspaces::api::write_workspace_file(&config, &task_id, &path, &text, &version).await
        })
    }

    pub fn read_stage_file(&self, task_id: &str, name: &str) -> Answer<StageFileText> {
        let (task_id, name) = (task_id.to_string(), name.to_string());
        self.with_config(move |config| async move {
            stages::api::read_stage_file(&config, &task_id, &name).await
        })
    }

    pub fn read_stage_file_bytes(&self, task_id: &str, name: &str) -> Answer<Vec<u8>> {
        let (task_id, name) = (task_id.to_string(), name.to_string());
        self.with_config(move |config| async move {
            stages::api::read_stage_file_bytes(&config, &task_id, &name).await
        })
    }

    pub fn write_stage_file(
        &self,
        task_id: &str,
        name: &str,
        text: String,
    ) -> Answer<StageFileText> {
        let (task_id, name) = (task_id.to_string(), name.to_string());
        self.with_config(move |config| async move {
            stages::api::write_stage_file(&config, &task_id, &name, &text).await
        })
    }

    pub fn list_attachments(&self, task_id: &str) -> Answer<Vec<Attachment>> {
        let task_id = task_id.to_string();
        self.with_config(move |config| async move {
            tasks::api::list_attachments(&config, &task_id).await
        })
    }

    pub fn read_attachment(&self, task_id: &str, name: &str) -> Answer<Vec<u8>> {
        let (task_id, name) = (task_id.to_string(), name.to_string());
        self.with_config(move |config| async move {
            tasks::api::read_attachment(&config, &task_id, &name).await
        })
    }
}
