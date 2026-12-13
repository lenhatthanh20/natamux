//! Find in Files and Replace in Files (T-0432, mockup "B. Grouped by file"): one dialog per
//! window that searches the text of the task's worktree through the daemon, 300 ms after an edit
//! (Enter at once), and lists the matching lines grouped by file. The state of each task and the
//! search history stay while the app runs. The rules are in `file_search_rules.rs`, the fields
//! in `file_search_fields.rs`, the list in `file_search_rows.rs`, what keys and row actions do
//! in `file_search_moves.rs`, the preview in `file_search_preview.rs` and the replace flow in
//! `file_search_replace.rs`.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Global, KeyContext, ScrollStrategy,
    Subscription, Task, UniformListScrollHandle, WeakEntity,
};
use natamux_core::workspaces::text_find::{FindOptions, is_valid};
use natamux_proto::workspaces::search::{SearchAnswer, SearchQuery};
use ui::prelude::*;

use super::draft_store::DraftStore;
use super::file_search_kept::carry_dismissed;
use super::file_search_preview::{SearchPreview, target_of};
pub use super::file_search_rules::SearchMode;
use super::file_search_rules::{
    LineKey, RowKey, SearchForm, SearchRow, TaskSearch, keep_selection, push_history, row_key,
    rows_of,
};
use crate::app::commands::DIALOG;
use crate::app::dashboard::{Dashboard, DashboardChange};
use crate::components::dialog::{DialogLayer, DialogSize, DialogView};
use crate::components::form::text_editor;
use crate::text_view::text_box::{TextBox, TextEvent};

/// The key context of the dialog, for the dialog keys of the shortcut sheet.
pub const FILE_SEARCH: &str = "FileSearch";

const DEBOUNCE: Duration = Duration::from_millis(300);
/// A search that takes longer shows "Searching…".
const SLOW: Duration = Duration::from_millis(200);

/// The state of each task and the history, while the app runs.
#[derive(Default)]
struct SearchMemory {
    tasks: Vec<(String, TaskSearch)>,
    history: Vec<String>,
    open: Option<WeakEntity<FileSearch>>,
}

impl Global for SearchMemory {}

fn memory(cx: &mut App) -> &mut SearchMemory {
    cx.default_global::<SearchMemory>()
}

/// The terms that ran, newest first.
pub(super) fn search_history(cx: &mut App) -> Vec<String> {
    memory(cx).history.clone()
}

/// Opens the dialog on the task's worktree, or focuses its search field when it is open.
/// `folder` sets the Directory scope; `term` fills the search field.
pub fn open_file_search(
    dashboard: &Entity<Dashboard>,
    task_id: &str,
    mode: SearchMode,
    folder: Option<String>,
    term: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let open = memory(cx).open.as_ref().and_then(WeakEntity::upgrade);
    let open = open.filter(|open| DialogLayer::is_open(cx) && open.read(cx).task_id == task_id);
    if let Some(open) = open {
        open.update(cx, |search, cx| {
            search.reopen(mode, folder, term, window, cx)
        });
        return;
    }
    let kept = memory(cx)
        .tasks
        .iter()
        .find(|(task, _)| task == task_id)
        .map(|(_, kept)| kept.clone())
        .unwrap_or_default();
    let search = cx.new(|cx| FileSearch::new(dashboard.clone(), task_id, kept, window, cx));
    memory(cx).open = Some(search.downgrade());
    DialogLayer::open(search.clone(), window, cx);
    search.update(cx, |search, cx| {
        search.reopen(mode, folder, term, window, cx)
    });
}

pub struct FileSearch {
    pub(super) dashboard: Entity<Dashboard>,
    pub(super) task_id: String,
    pub(super) mode: SearchMode,
    pub(super) field: TextBox,
    pub(super) replace: TextBox,
    pub(super) folder: TextBox,
    pub(super) mask: TextBox,
    pub(super) options: FindOptions,
    pub(super) preserve_case: bool,
    pub(super) in_folder: bool,
    pub(super) answer: Option<Rc<SearchAnswer>>,
    /// The query the answer is for; a new one clears the folded and dismissed rows.
    pub(super) searched: Option<SearchQuery>,
    /// The query of the latest request, so an edit that keeps it searches nothing.
    pub(super) last_query: Option<SearchQuery>,
    pub(super) folded: BTreeSet<String>,
    pub(super) dismissed: BTreeSet<LineKey>,
    pub(super) rows: Vec<SearchRow>,
    pub(super) selected: usize,
    /// The task's files with unsaved edits.
    pub(super) unsaved: Vec<String>,
    request: u64,
    pub(super) invalid: bool,
    pub(super) failed: bool,
    searching: bool,
    pub(super) slow: bool,
    /// A replace request is out.
    pub(super) replacing: bool,
    pub(super) preview: Entity<SearchPreview>,
    pub(super) scroll: UniformListScrollHandle,
    focus: FocusHandle,
    pub(super) list_focus: FocusHandle,
    pub(super) scope_focus: FocusHandle,
    pub(super) debounce: Option<Task<()>>,
    _search: Option<Task<()>>,
    _slow: Option<Task<()>>,
    pub(super) _replace: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// The toggles of the search and replace fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Switch {
    Case,
    Word,
    Regex,
    KeepCase,
}

impl FileSearch {
    fn new(
        dashboard: Entity<Dashboard>,
        task_id: &str,
        kept: TaskSearch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let boxed = |placeholder: &str, text: &str, window: &mut Window, cx: &mut Context<Self>| {
            let field = text_editor(placeholder, None, window, cx);
            field.set_text(text.to_owned(), window, cx);
            field
        };
        let form = &kept.form;
        let field = boxed("Search", &form.term, window, cx);
        let replace = boxed("Replace", &form.with, window, cx);
        let folder = boxed("Folder", &form.folder, window, cx);
        let mask = boxed("File mask: *.rs, !*_tests.rs", &form.mask, window, cx);
        let mut subscriptions: Vec<Subscription> = [&field, &replace, &folder, &mask]
            .into_iter()
            .map(|text_box| {
                text_box.subscribe(cx, |this: &mut Self, _, event, cx| {
                    if event == TextEvent::Edited {
                        this.edited(cx);
                    }
                })
            })
            .collect();
        subscriptions.extend(Self::watch(&dashboard, cx));
        let unsaved = DraftStore::global(cx).read(cx).unsaved_paths(task_id);
        let preview = cx.new(|_| SearchPreview::new(dashboard.clone(), task_id));
        let mut search = FileSearch {
            dashboard,
            task_id: task_id.to_owned(),
            mode: kept.mode,
            field,
            replace,
            folder,
            mask,
            options: form.options,
            preserve_case: form.preserve_case,
            in_folder: form.in_folder,
            answer: kept.answer.clone(),
            searched: kept.searched.clone(),
            last_query: None,
            folded: kept.folded.clone(),
            dismissed: kept.dismissed.clone(),
            rows: Vec::new(),
            selected: 0,
            unsaved,
            request: 0,
            invalid: false,
            failed: false,
            searching: false,
            slow: false,
            replacing: false,
            preview,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            list_focus: cx.focus_handle().tab_stop(true),
            scope_focus: cx.focus_handle().tab_stop(true),
            debounce: None,
            _search: None,
            _slow: None,
            _replace: None,
            _subscriptions: subscriptions,
        };
        search.rebuild(kept.selected);
        search
    }

    /// A change of this task's workspace searches again; the drafts give the files with unsaved edits.
    fn watch(dashboard: &Entity<Dashboard>, cx: &mut Context<Self>) -> [Subscription; 2] {
        let drafts = DraftStore::global(cx);
        [
            // Only this task's workspace: other tasks' agents write files all the time.
            cx.subscribe(dashboard, |this, _, change: &DashboardChange, cx| {
                if matches!(change, DashboardChange::WorkspaceChanged(id) if *id == this.task_id) {
                    this.schedule(cx);
                }
            }),
            cx.observe(&drafts, |this, drafts, cx| {
                this.unsaved = drafts.read(cx).unsaved_paths(&this.task_id);
                cx.notify();
            }),
        ]
    }

    /// The dialog opens, or opens again: the mode, the folder and the term asked for, a fresh
    /// search, and the keyboard in the search field with its term selected.
    fn reopen(
        &mut self,
        mode: SearchMode,
        folder: Option<String>,
        term: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_mode(mode, cx);
        if let Some(folder) = folder {
            self.in_folder = true;
            self.folder.set_text(folder, window, cx);
        }
        match term {
            Some(term) => self.field.set_text(term, window, cx),
            None => self.field.select_all(window, cx),
        }
        window.focus(&self.field.focus_handle(cx), cx);
        self.run_search(cx);
    }

    pub(super) fn form(&self, cx: &App) -> SearchForm {
        SearchForm {
            term: self.field.text(cx),
            with: self.replace.text(cx),
            options: self.options,
            preserve_case: self.preserve_case,
            in_folder: self.in_folder,
            folder: self.folder.text(cx),
            mask: self.mask.text(cx),
        }
    }

    fn kept(&self, cx: &App) -> TaskSearch {
        TaskSearch {
            form: self.form(cx),
            mode: self.mode,
            answer: self.answer.clone(),
            searched: self.searched.clone(),
            folded: self.folded.clone(),
            dismissed: self.dismissed.clone(),
            selected: self.selected_key(),
        }
    }

    /// Keeps the state for the task, and draws again.
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        let (task, kept) = (self.task_id.clone(), self.kept(cx));
        let tasks = &mut memory(cx).tasks;
        tasks.retain(|(known, _)| *known != task);
        tasks.push((task, kept));
        cx.notify();
    }

    pub(super) fn selected_key(&self) -> Option<RowKey> {
        row_key(self.answer.as_ref()?, *self.rows.get(self.selected)?)
    }

    /// The rows of the answer as it is now, the row of `key` selected.
    pub(super) fn rebuild(&mut self, key: Option<RowKey>) {
        let hide = self.mode == SearchMode::Find;
        let Some(answer) = self.answer.as_ref() else {
            self.rows.clear();
            self.selected = 0;
            return;
        };
        self.rows = rows_of(answer, &self.folded, &self.dismissed, hide);
        self.selected = keep_selection(answer, &self.rows, key.as_ref());
    }

    pub(super) fn edited(&mut self, cx: &mut Context<Self>) {
        if self.last_query.as_ref() == Some(&self.form(cx).query()) {
            // Only the replace text changed: the rows show the new change.
            cx.notify();
            return;
        }
        self.schedule(cx);
    }

    /// Searches after the wait, unless another edit comes first.
    fn schedule(&mut self, cx: &mut Context<Self>) {
        self.debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            this.update(cx, |this, cx| this.run_search(cx)).ok();
        }));
    }

    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        self.debounce = None;
        let form = self.form(cx);
        let query = form.query();
        self.last_query = Some(query.clone());
        self.request += 1;
        let request = self.request;
        self.invalid = !query.term.is_empty() && !is_valid(&query.term, form.options);
        self.failed = false;
        self.searching = false;
        self.slow = false;
        if query.term.is_empty() || self.invalid {
            self._search = None;
            self.set_answer(None, cx);
            return;
        }
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        push_history(&mut memory(cx).history, &query.term);
        let answer = source.search_files(&self.task_id, query.clone());
        self.searching = true;
        self.preview
            .update(cx, |preview, cx| preview.set_searching(true, true, cx));
        self._slow = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SLOW).await;
            this.update(cx, |this, cx| {
                if this.request == request && this.searching {
                    this.slow = true;
                    cx.notify();
                }
            })
            .ok();
        }));
        self._search = Some(cx.spawn(async move |this, cx| {
            let answer = answer.await.ok();
            this.update(cx, |this, cx| this.got(request, query, answer, cx))
                .ok();
        }));
        cx.notify();
    }

    /// An answer of an older request is dropped.
    fn got(
        &mut self,
        request: u64,
        query: SearchQuery,
        answer: Option<SearchAnswer>,
        cx: &mut Context<Self>,
    ) {
        if request != self.request {
            return;
        }
        self.searching = false;
        self.slow = false;
        self.failed = answer.is_none();
        if answer.is_some() && self.searched.as_ref() != Some(&query) {
            self.folded.clear();
            self.dismissed.clear();
        } else if let (Some(old), Some(new)) = (&self.answer, &answer) {
            self.dismissed = carry_dismissed(old, new, &self.dismissed);
        }
        if answer.is_some() {
            self.searched = Some(query);
        }
        self.set_answer(answer.map(Rc::new), cx);
    }

    fn set_answer(&mut self, answer: Option<Rc<SearchAnswer>>, cx: &mut Context<Self>) {
        let key = self.selected_key();
        self.answer = answer;
        self.rebuild(key);
        self.moved(cx);
    }

    /// After the selection moved: it is in view, the preview follows.
    pub(super) fn moved(&mut self, cx: &mut Context<Self>) {
        if !self.rows.is_empty() {
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        }
        let target = self.answer.as_ref().and_then(|answer| {
            target_of(
                answer,
                *self.rows.get(self.selected)?,
                self.searched.as_ref()?,
            )
        });
        let searching = self.searching;
        let has_query = self.last_query.as_ref().is_some_and(|q| !q.term.is_empty());
        self.preview.update(cx, |preview, cx| {
            preview.set_searching(searching, has_query, cx);
            preview.show(target, cx);
        });
        self.changed(cx);
    }
}

impl EventEmitter<DismissEvent> for FileSearch {}

impl Focusable for FileSearch {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DialogView for FileSearch {
    fn size(&self) -> DialogSize {
        DialogSize::Fill
    }

    fn tab_ring(&self, cx: &App) -> Vec<FocusHandle> {
        let mut ring = vec![self.field.focus_handle(cx)];
        if self.mode == SearchMode::Replace {
            ring.push(self.replace.focus_handle(cx));
        }
        ring.push(self.scope_focus.clone());
        if self.in_folder {
            ring.push(self.folder.focus_handle(cx));
        }
        ring.push(self.mask.focus_handle(cx));
        ring.push(self.list_focus.clone());
        ring
    }

    fn busy(&self, _: &App) -> bool {
        self.replacing
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_row(self.selected, window, cx);
    }
}

impl Render for FileSearch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut context = KeyContext::new_with_defaults();
        context.add(DIALOG);
        context.add(FILE_SEARCH);
        let colors = cx.theme().colors();
        let (border, border_variant) = (colors.border, colors.border_variant);
        v_flex()
            .key_context(context)
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .size_full()
            .overflow_hidden()
            .elevation_3(cx)
            .rounded(px(10.))
            .child(self.render_title(cx))
            .child(self.render_fields(window, cx))
            .child(
                v_flex()
                    .id("file-search-list")
                    .track_focus(&self.list_focus)
                    .flex_1()
                    .min_h_0()
                    .py(rems_from_px(4_f32))
                    .border_t_1()
                    .border_color(border_variant)
                    .child(self.render_list(cx)),
            )
            .child(
                div()
                    .flex_none()
                    .h(rems_from_px(140_f32))
                    .border_t_1()
                    .border_color(border)
                    .child(self.preview.clone()),
            )
            .child(self.render_footer(cx))
    }
}

#[cfg(test)]
#[path = "file_search_tests.rs"]
mod tests;
