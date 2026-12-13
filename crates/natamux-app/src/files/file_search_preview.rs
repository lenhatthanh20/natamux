//! The preview of Find in Files (T-0432): the file of the selected row in a read-only code view
//! with syntax colours, every match of the term on the search colour and the selected row's
//! match active, its line in the middle. The read starts 100 ms after the selection settles;
//! a newer selection drops an older read. The last 8 texts stay while the dialog is open.

use std::rc::Rc;
use std::time::Duration;

use gpui::{Entity, Task};
use natamux_core::workspaces::text_find::{FindOptions, find_ranges};
use natamux_proto::workspaces::files::WorkspaceFile;
use natamux_proto::workspaces::search::{SearchAnswer, SearchQuery};
use ui::prelude::*;

use super::file_icon_view::file_icon;
use super::file_search_rules::{SearchRow, line_of};
use crate::app::dashboard::Dashboard;
use crate::git::change_rules::split_path;
use crate::git::code_target::FindTarget;
use crate::text_view::code_view::CodeView;

const SETTLE: Duration = Duration::from_millis(100);
/// File texts kept.
const KEPT: usize = 8;

pub const EMPTY: &str = "Type to search in files.";
const SEARCHING: &str = "Searching…";
const NO_RESULTS: &str = "No results.";
pub const UNREADABLE: &str = "Could not read the file.";

/// The hint of an empty preview: only an empty query gets the typing hint.
pub fn idle_text(searching: bool, has_query: bool) -> &'static str {
    match (searching, has_query) {
        (true, _) => SEARCHING,
        (false, true) => NO_RESULTS,
        (false, false) => EMPTY,
    }
}

/// The file to show, the match to make active, and the term that finds the others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewTarget {
    pub path: String,
    pub version: String,
    /// The byte where the active match starts.
    pub start: u64,
    pub term: String,
    pub options: FindOptions,
}

/// The target of a row: its first match, or a header's first line.
pub fn target_of(
    answer: &SearchAnswer,
    row: SearchRow,
    query: &SearchQuery,
) -> Option<PreviewTarget> {
    let file = answer.files.get(row.file())?;
    let line = match row {
        SearchRow::Match { file, line } => line_of(answer, file, line)?,
        SearchRow::Header { .. } => file.matches.first()?,
    };
    Some(PreviewTarget {
        path: file.path.clone(),
        version: file.version.clone(),
        start: line.start,
        term: query.term.clone(),
        options: FindOptions {
            match_case: query.match_case,
            whole_word: query.whole_word,
            regex: query.regex,
        },
    })
}

pub struct SearchPreview {
    dashboard: Entity<Dashboard>,
    task_id: String,
    /// Path, version of the search answer, text; the oldest first.
    cache: Vec<(String, String, Rc<str>)>,
    target: Option<PreviewTarget>,
    /// The text of the target, waiting for the next draw to show it (a view needs the window).
    ready: Option<Rc<str>>,
    shown: Option<(PreviewTarget, CodeView)>,
    note: Option<&'static str>,
    /// A search runs and has no answer yet: the idle hint would be wrong.
    searching: bool,
    /// The query has a term, so an empty preview means no result, not "type something".
    has_query: bool,
    request: u64,
    _read: Option<Task<()>>,
}

impl SearchPreview {
    pub fn new(dashboard: Entity<Dashboard>, task_id: &str) -> Self {
        SearchPreview {
            dashboard,
            task_id: task_id.to_owned(),
            cache: Vec::new(),
            target: None,
            ready: None,
            shown: None,
            note: None,
            searching: false,
            has_query: false,
            request: 0,
            _read: None,
        }
    }

    fn cached(&self, target: &PreviewTarget) -> Option<Rc<str>> {
        self.cache
            .iter()
            .find(|(path, version, _)| *path == target.path && *version == target.version)
            .map(|(_, _, text)| text.clone())
    }

    pub fn set_searching(&mut self, searching: bool, has_query: bool, cx: &mut Context<Self>) {
        if self.searching != searching || self.has_query != has_query {
            self.searching = searching;
            self.has_query = has_query;
            cx.notify();
        }
    }

    /// Shows `target`, from the cache at once or after a read.
    pub fn show(&mut self, target: Option<PreviewTarget>, cx: &mut Context<Self>) {
        if target == self.target {
            return;
        }
        self.request += 1;
        self.target = target.clone();
        self.note = None;
        self.ready = None;
        self._read = None;
        let Some(target) = target else {
            self.shown = None;
            cx.notify();
            return;
        };
        if let Some(text) = self.cached(&target) {
            self.ready = Some(text);
            cx.notify();
            return;
        }
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        let (request, task) = (self.request, self.task_id.clone());
        self._read = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let read = source.read_workspace_file(&task, &target.path).await;
            this.update(cx, |this, cx| {
                this.read_done(request, target, read.ok(), cx)
            })
            .ok();
        }));
    }

    fn read_done(
        &mut self,
        request: u64,
        target: PreviewTarget,
        file: Option<WorkspaceFile>,
        cx: &mut Context<Self>,
    ) {
        if request != self.request {
            return;
        }
        match file.and_then(|file| file.text) {
            Some(text) => {
                let text: Rc<str> = Rc::from(text);
                self.cache.retain(|(path, _, _)| *path != target.path);
                self.cache
                    .push((target.path.clone(), target.version.clone(), text.clone()));
                if self.cache.len() > KEPT {
                    self.cache.remove(0);
                }
                self.ready = Some(text);
            }
            None => {
                self.note = Some(UNREADABLE);
                self.shown = None;
            }
        }
        cx.notify();
    }

    /// The view of a ready text: the shown one when the file is the same, else a new one.
    fn take_ready(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(target), Some(text)) = (self.target.clone(), self.ready.take()) else {
            return;
        };
        let same = self
            .shown
            .as_ref()
            .is_some_and(|(old, _)| old.path == target.path && old.version == target.version);
        let view = match self.shown.take() {
            Some((_, view)) if same => view,
            _ => {
                let view = CodeView::editor(&target.path, &text, window, cx);
                view.text_box().set_read_only(true, cx);
                view
            }
        };
        let ranges = find_ranges(&text, &target.term, target.options).unwrap_or_default();
        let start = usize::try_from(target.start).unwrap_or(usize::MAX);
        let active = ranges.iter().position(|range| range.start >= start);
        view.show_matches(&ranges, active, cx);
        if let Some(range) = active.and_then(|at| ranges.get(at)) {
            view.select(range.clone(), window, cx);
        }
        self.shown = Some((target, view));
    }
}

impl Render for SearchPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.take_ready(window, cx);
        let Some((target, view)) = &self.shown else {
            let idle = idle_text(self.searching, self.has_query);
            let empty = self.target.is_none().then_some(idle);
            let text = self.note.or(empty).unwrap_or("");
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(Label::new(text).size(LabelSize::Small).color(Color::Muted))
                .into_any_element();
        };
        let (folder, name) = split_path(&target.path);
        let small = LabelSize::Custom(rems_from_px(12_f32));
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_none()
                    .h(rems_from_px(28_f32))
                    .px(rems_from_px(12_f32))
                    .gap(rems_from_px(8_f32))
                    .child(file_icon(&target.path, cx).flex_none().size_3p5())
                    .child(Label::new(name.to_owned()).size(small).single_line())
                    .child(
                        Label::new(folder.trim_end_matches('/').to_owned())
                            .size(small)
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(view.text_box()),
            )
            .into_any_element()
    }
}
