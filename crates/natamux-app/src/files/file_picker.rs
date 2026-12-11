//! Open a file by name (Mod+P, T-0402): a dialog that lists the files of the task's worktree,
//! narrowed as you type (`file_picker_rules.rs`). Up and Down move, Enter or a click opens the
//! file in the editor tab; `name:120:5` also puts the cursor on that line and column. The list
//! comes from the daemon once per task and is kept until the workspace changes
//! (`workspace.dirty`); the open and the closed files show at once.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, HighlightStyle,
    KeyDownEvent, ScrollHandle, StyledText, Subscription, Task,
};
use ui::prelude::*;

use super::file_icon_view::file_icon;
use super::file_picker_rules::{FileGroup, FileRow, Newest, file_rows, parse_query};
use crate::app::dashboard::Dashboard;
use crate::components::dialog::{DialogLayer, DialogSize, DialogView};
use crate::components::form::text_editor;
use crate::components::icons::icon_path;
use crate::components::scrollbars::scroll_area;
use crate::git::change_rules::split_path;
use crate::text_view::text_box::{TextBox, TextEvent};

/// Rows shown at once before the list scrolls.
const MAX_SHOWN: usize = 12;
const ROW_H: f32 = 26.;
const LABEL_H: f32 = 20.;
/// The daemon lists this many files at most.
const LISTED_MAX: usize = 200_000;
/// A longer list is ranked off the UI thread; a shorter one at once, with no frame of old rows.
const RANK_AT_ONCE: usize = 2_000;

pub const LOADING: &str = "Loading files\u{2026}";
pub const FAILED: &str = "Could not list the files.";
pub const NO_MATCH: &str = "No file matches.";
pub const NO_RECENT: &str = "Type a file name.";
pub const TRUNCATED: &str = "Only the first 200000 files are listed.";
pub const PLACEHOLDER: &str = "Search files by name (name:line, dir/name, *.rs)";

/// A line of the list: a group label, the row at that index of `rows`, or the last note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Label(FileGroup),
    Row(usize),
    Truncated,
}

/// The lines of the list: a label where the group changes, then the rows.
fn list_items(rows: &[FileRow], truncated: bool) -> Vec<Item> {
    let mut items = Vec::new();
    let mut group = None;
    for (index, row) in rows.iter().enumerate() {
        if group != Some(row.group) {
            group = Some(row.group);
            items.push(Item::Label(row.group));
        }
        items.push(Item::Row(index));
    }
    if truncated {
        items.push(Item::Truncated);
    }
    items
}

/// The height of the list: the lines up to the last of the first `MAX_SHOWN` rows.
fn shown_height(items: &[Item]) -> f32 {
    let (mut rows, mut height) = (0, 0.);
    for item in items {
        match item {
            Item::Label(_) => height += LABEL_H,
            Item::Row(_) if rows == MAX_SHOWN => break,
            Item::Row(_) => {
                rows += 1;
                height += ROW_H;
            }
            Item::Truncated => height += ROW_H,
        }
    }
    height
}

/// `text` with the char `ranges` in the accent colour and semibold.
fn marked(text: &str, ranges: &[Range<usize>], cx: &App) -> StyledText {
    let style = HighlightStyle {
        color: Some(cx.theme().colors().text_accent),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let starts: Vec<usize> = text
        .char_indices()
        .map(|(byte, _)| byte)
        .chain([text.len()])
        .collect();
    let marks = ranges
        .iter()
        .filter_map(|range| Some(*starts.get(range.start)?..*starts.get(range.end)?))
        .filter(|bytes| bytes.start < bytes.end)
        .map(|bytes| (bytes, style))
        .collect::<Vec<_>>();
    StyledText::new(text.to_owned()).with_highlights(marks)
}

/// The files of the worktree, as the daemon lists them. An `Arc`, so a ranking can read them
/// on a background thread.
enum Listed {
    Loading,
    Failed,
    Ready(Arc<Vec<String>>),
}

/// Opens the picker on the files of `task_id`.
pub fn open_file_picker(
    dashboard: &Entity<Dashboard>,
    task_id: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let (dashboard, task_id) = (dashboard.clone(), task_id.to_owned());
    let picker = cx.new(|cx| {
        let input = text_editor(PLACEHOLDER, None, window, cx);
        let edits = input.subscribe(cx, |this: &mut FilePicker, _, event, cx| {
            if event == TextEvent::Edited {
                this.refresh(cx);
            }
        });
        let recent = {
            let files = &dashboard.read(cx).files;
            let open = files.editor_files(&task_id).iter().cloned();
            let closed = files.closed_files(&task_id).into_iter().map(String::from);
            open.chain(closed).collect()
        };
        let kept = dashboard.read(cx).files.file_list(&task_id);
        let read = kept.is_none();
        // The kept list has no flag: a full list is taken as cut.
        let truncated = kept.as_ref().is_some_and(|files| files.len() >= LISTED_MAX);
        // shortcut: the dashboard keeps the list in an `Rc`, so each open copies it (up to
        // LISTED_MAX names) on the UI thread; an `Arc` there would remove the copy.
        let files = match kept {
            Some(kept) => Listed::Ready(Arc::new(Vec::clone(&kept))),
            None => Listed::Loading,
        };
        let mut picker = FilePicker {
            dashboard,
            task_id,
            input,
            files,
            recent,
            truncated,
            rows: Vec::new(),
            items: Vec::new(),
            active: 0,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
            newest: Newest::default(),
            ranking: None,
            _edits: edits,
        };
        if read {
            picker.read_files(cx);
        }
        picker.refresh(cx);
        picker
    });
    let first = picker.read(cx).input.focus_handle(cx);
    DialogLayer::open(picker, window, cx);
    window.focus(&first, cx);
}

pub struct FilePicker {
    dashboard: Entity<Dashboard>,
    task_id: String,
    input: TextBox,
    files: Listed,
    /// The open files, then the ones closed last.
    recent: Vec<String>,
    /// The rows for the text typed, worked out when it or the list changes.
    rows: Vec<FileRow>,
    /// The lines of the list: the rows with their group labels.
    items: Vec<Item>,
    /// The list answer was cut by the daemon.
    truncated: bool,
    /// The selected row (an index of `rows`, never a label).
    active: usize,
    scroll: ScrollHandle,
    focus: FocusHandle,
    newest: Newest,
    /// The ranking that runs now; a newer one drops it.
    ranking: Option<Task<()>>,
    _edits: Subscription,
}

impl FilePicker {
    fn read_files(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            self.files = Listed::Failed;
            return;
        };
        let answer = source.list_files(&self.task_id);
        let mark = self.dashboard.read(cx).files.list_mark();
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            this.update(cx, |this, cx| {
                this.files = match answer {
                    Ok(list) => {
                        this.truncated = list.truncated || list.files.len() >= LISTED_MAX;
                        this.keep(Arc::new(list.files), mark, cx)
                    }
                    Err(_) => Listed::Failed,
                };
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The task keeps the list for the next Mod+P, until its workspace changes.
    fn keep(&self, list: Arc<Vec<String>>, mark: u64, cx: &mut Context<Self>) -> Listed {
        let (task, kept) = (self.task_id.clone(), Rc::new(Vec::clone(&list)));
        self.dashboard.update(cx, |dashboard, _| {
            dashboard.files.keep_file_list(&task, kept, mark)
        });
        Listed::Ready(list)
    }

    /// Ranks the files for the text typed. A long list is ranked on a background thread and the
    /// old rows stay until the newest query's rows come.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.input.text(cx);
        let ranking = self.newest.start();
        let files = match &self.files {
            Listed::Ready(files) => Arc::clone(files),
            _ => Arc::default(),
        };
        if files.len() <= RANK_AT_ONCE || parse_query(&query).0.is_empty() {
            self.ranking = None;
            let rows = file_rows(&files, &self.recent, &query);
            self.show(ranking, rows, cx);
            return;
        }
        let recent = self.recent.clone();
        let rows = cx
            .background_executor()
            .spawn(async move { file_rows(&files, &recent, &query) });
        self.ranking = Some(cx.spawn(async move |this, cx| {
            let rows = rows.await;
            this.update(cx, |this, cx| this.show(ranking, rows, cx))
                .ok();
        }));
    }

    fn show(&mut self, ranking: u64, rows: Vec<FileRow>, cx: &mut Context<Self>) {
        // A newer query is out: its rows come later.
        if !self.newest.is_newest(ranking) {
            return;
        }
        self.rows = rows;
        self.items = list_items(&self.rows, self.truncated);
        self.active = 0;
        self.scroll.scroll_to_item(0);
        cx.notify();
    }

    /// What the dialog says under its rows, or in their place.
    fn note(&self, cx: &App) -> Option<&'static str> {
        match self.files {
            Listed::Loading => Some(LOADING),
            Listed::Failed => Some(FAILED),
            Listed::Ready(_) if !self.rows.is_empty() => None,
            Listed::Ready(_) if self.input.text(cx).trim().is_empty() => Some(NO_RECENT),
            Listed::Ready(_) => Some(NO_MATCH),
        }
    }

    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index).cloned() else {
            return;
        };
        cx.emit(DismissEvent);
        let (dashboard, task) = (self.dashboard.clone(), self.task_id.clone());
        window.defer(cx, move |_, cx| {
            dashboard.update(cx, |dashboard, cx| match row.line {
                Some(line) => dashboard.open_file_at(&task, &row.path, line, cx),
                None => dashboard.open_file(&task, &row.path, cx),
            });
        });
    }

    fn step(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        self.active = if down {
            (self.active + 1) % count
        } else {
            (self.active + count - 1) % count
        };
        let line = self
            .items
            .iter()
            .position(|item| *item == Item::Row(self.active));
        // A first row shows its label too.
        let line = if self.active == 0 {
            0
        } else {
            line.unwrap_or(0)
        };
        self.scroll.scroll_to_item(line);
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers.modified() {
            return;
        }
        match keys.key.as_str() {
            "down" => self.step(true, cx),
            "up" => self.step(false, cx),
            "enter" => self.pick(self.active, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_label(group: FileGroup, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        h_flex()
            .flex_none()
            .h(rems_from_px(LABEL_H))
            .items_center()
            .child(div().flex_1().h(px(1.)).bg(colors.border_variant))
            .child(
                div()
                    .px(rems_from_px(12.0_f32))
                    .text_size(rems_from_px(11.0_f32))
                    .text_color(colors.text_muted)
                    .child(group.label()),
            )
            .into_any_element()
    }

    fn render_note(cx: &App) -> AnyElement {
        h_flex()
            .flex_none()
            .h(rems_from_px(ROW_H))
            .px(rems_from_px(12.0_f32))
            .items_center()
            .text_xs()
            .text_color(cx.theme().colors().text_muted)
            .child(TRUNCATED)
            .into_any_element()
    }

    fn render_row(&self, index: usize, row: &FileRow, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let (folder, name) = split_path(&row.path);
        let folder = folder.trim_end_matches('/');
        let (selected, hover, ink, muted) = (
            colors.element_selected,
            colors.element_hover,
            colors.text,
            colors.text_muted,
        );
        let clipped = |text: StyledText| {
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(text)
        };
        h_flex()
            .id(("file-picker-row", index))
            .flex_none()
            .w_full()
            .h(rems_from_px(ROW_H))
            .px(rems_from_px(12.0_f32))
            .gap_2()
            .items_center()
            .when(index == self.active, |this| this.bg(selected))
            .hover(move |style| style.bg(hover))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(index, window, cx)))
            .child(file_icon(&row.path, cx).size(rems_from_px(14.0_f32)))
            .child(
                clipped(marked(name, &row.name_ranges, cx))
                    .flex_none()
                    .text_color(ink),
            )
            .child(
                clipped(marked(folder, &row.folder_ranges, cx))
                    .flex_1()
                    .text_xs()
                    .text_color(muted),
            )
            .into_any_element()
    }

    fn render_items(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.items
            .iter()
            .filter_map(|item| match item {
                Item::Label(group) => Some(Self::render_label(*group, cx)),
                Item::Row(index) => Some(self.render_row(*index, self.rows.get(*index)?, cx)),
                Item::Truncated => Some(Self::render_note(cx)),
            })
            .collect()
    }
}

impl EventEmitter<DismissEvent> for FilePicker {}

impl Focusable for FilePicker {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DialogView for FilePicker {
    fn size(&self) -> DialogSize {
        DialogSize::Wide
    }

    fn tab_ring(&self, cx: &App) -> Vec<FocusHandle> {
        vec![self.input.focus_handle(cx)]
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(self.active, window, cx);
    }
}

impl Render for FilePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let note = self.note(cx).map(|text| {
            div()
                .px(rems_from_px(12.0_f32))
                .py_2()
                .child(Label::new(text).size(LabelSize::Small).color(Color::Muted))
        });
        let colors = cx.theme().colors();
        let field = h_flex()
            .h(rems_from_px(32.0_f32))
            .px_2p5()
            .gap_2()
            .items_center()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.editor_background)
            .child(
                Icon::from_path(icon_path("search"))
                    .size(IconSize::Small)
                    .color(Color::Muted),
            )
            .child(div().flex_1().min_w_0().child(self.input.clone()));
        let lines = self.render_items(cx);
        let list = (!lines.is_empty()).then(|| {
            let list = v_flex()
                .id("file-picker-rows")
                .max_h(rems_from_px(shown_height(&self.items)))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(lines);
            scroll_area(list, &self.scroll, window, cx)
        });
        // No title bar and no footer: the placeholder carries the hints.
        let frame = v_flex()
            .w_full()
            .overflow_hidden()
            .elevation_3(cx)
            .rounded(px(10.))
            .child(
                div()
                    .px(rems_from_px(10.0_f32))
                    .pt(rems_from_px(10.0_f32))
                    .pb(rems_from_px(4.0_f32))
                    .child(field),
            )
            .children(list)
            .children(note)
            .child(div().h(rems_from_px(6.0_f32)));
        div()
            .key_context("Dialog")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .child(frame)
    }
}

#[cfg(test)]
#[path = "file_picker_tests.rs"]
mod tests;
