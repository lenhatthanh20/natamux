//! The file calls of screen 6 (Files tab, editor tab, Docs tab), from the daemon or the fake.

use natamux_client::Answer;
use natamux_proto::stages::actions::StageFileText;
use natamux_proto::tasks::attachments::Attachment;
use natamux_proto::workspaces::files::{FileList, SavedFile, TreeEntry, WorkspaceFile};
use natamux_proto::workspaces::search::{ReplaceAnswer, ReplaceRequest, SearchAnswer, SearchQuery};
use natamux_proto::workspaces::symbols::{
    DefinitionQuery, IndexState, SymbolList, UsageList, UsageQuery,
};

use super::Source;

impl Source {
    /// One folder of the worktree; the root is the empty path.
    pub fn list_folder(&self, task_id: &str, folder: &str) -> Answer<Vec<TreeEntry>> {
        self.ask(
            |c| c.list_folder(task_id, folder),
            |f| f.list_folder(task_id, folder),
        )
    }

    /// Every file of the worktree that git tracks or would add.
    pub fn list_files(&self, task_id: &str) -> Answer<FileList> {
        self.ask(|c| c.list_files(task_id), |f| f.list_files(task_id))
    }

    /// The matching lines of the files of the worktree.
    pub fn search_files(&self, task_id: &str, query: SearchQuery) -> Answer<SearchAnswer> {
        let fake = query.clone();
        self.ask(
            |c| c.search_files(task_id, query),
            |f| f.search_files(task_id, fake),
        )
    }

    /// Replaces matches in files; a file that changed since the search is skipped.
    pub fn replace_in_files(
        &self,
        task_id: &str,
        request: ReplaceRequest,
    ) -> Answer<ReplaceAnswer> {
        let fake = request.clone();
        self.ask(
            |c| c.replace_in_files(task_id, request),
            |f| f.replace_in_files(task_id, fake),
        )
    }

    /// Where a name is defined (T-0434). The daemon waits while the worktree is indexed.
    pub fn definitions(&self, task_id: &str, query: DefinitionQuery) -> Answer<SymbolList> {
        let fake = query.clone();
        self.ask(
            |c| c.definitions(task_id, query),
            |f| f.definitions(task_id, &fake),
        )
    }

    /// One page of the usages of a name (T-0443). The daemon waits while the worktree is indexed.
    pub fn usages(&self, task_id: &str, query: UsageQuery) -> Answer<UsageList> {
        let fake = query.clone();
        self.ask(|c| c.usages(task_id, query), |f| f.usages(task_id, &fake))
    }

    /// The symbols of the worktree whose name fuzzy-matches `query`.
    pub fn symbols(&self, task_id: &str, query: &str, types: &str) -> Answer<SymbolList> {
        self.ask(
            |c| c.symbols(task_id, query, types),
            |f| f.symbols(task_id, query),
        )
    }

    pub fn symbol_state(&self, task_id: &str) -> Answer<IndexState> {
        self.ask(|c| c.symbol_state(task_id), |f| f.symbol_state(task_id))
    }

    /// Sends the user's file extensions, so the daemon builds the code index with them before
    /// the first lookup.
    pub fn set_symbol_types(&self, types: &str) -> Answer<()> {
        self.ask(|c| c.set_symbol_types(types), |_| Ok(()))
    }

    /// Sends the switch of the code index (Settings > Editor).
    pub fn set_symbol_index(&self, on: bool) -> Answer<()> {
        self.ask(|c| c.set_symbol_index(on), |f| f.set_symbol_index())
    }

    pub fn read_workspace_file(&self, task_id: &str, path: &str) -> Answer<WorkspaceFile> {
        self.ask(
            |c| c.read_workspace_file(task_id, path),
            |f| f.read_workspace_file(task_id, path),
        )
    }

    /// `version` is what the read answered; the daemon refuses an old one with 409.
    pub fn write_workspace_file(
        &self,
        task_id: &str,
        path: &str,
        text: String,
        version: String,
    ) -> Answer<SavedFile> {
        let (fake_text, fake_version) = (text.clone(), version.clone());
        self.ask(
            |c| c.write_workspace_file(task_id, path, text, version),
            |f| f.write_workspace_file(task_id, path, fake_text, fake_version),
        )
    }

    pub fn read_stage_file(&self, task_id: &str, name: &str) -> Answer<StageFileText> {
        self.ask(
            |c| c.read_stage_file(task_id, name),
            |f| f.read_stage_file(task_id, name),
        )
    }

    pub fn write_stage_file(
        &self,
        task_id: &str,
        name: &str,
        text: String,
    ) -> Answer<StageFileText> {
        let fake = text.clone();
        self.ask(
            |c| c.write_stage_file(task_id, name, text),
            |f| f.write_stage_file(task_id, name, fake),
        )
    }

    pub fn read_stage_file_bytes(&self, task_id: &str, name: &str) -> Answer<Vec<u8>> {
        self.ask(
            |c| c.read_stage_file_bytes(task_id, name),
            |f| f.read_stage_file_bytes(task_id, name),
        )
    }

    pub fn list_attachments(&self, task_id: &str) -> Answer<Vec<Attachment>> {
        self.ask(
            |c| c.list_attachments(task_id),
            |f| f.list_attachments(task_id),
        )
    }

    pub fn read_attachment(&self, task_id: &str, name: &str) -> Answer<Vec<u8>> {
        self.ask(
            |c| c.read_attachment(task_id, name),
            |f| f.read_attachment(task_id, name),
        )
    }
}
