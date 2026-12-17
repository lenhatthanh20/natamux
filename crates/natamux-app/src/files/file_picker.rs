//! Open a file by name (Mod+P, T-0402): a dialog that lists the files of the task's worktree,
//! narrowed as you type (`file_picker_rules.rs`). Up and Down move, Enter or a click opens the
//! file in the editor tab; `name:120:5` also puts the cursor on that line and column. The list
//! comes from the daemon once per task and is kept until the workspace changes
//! (`workspace.dirty`); the open and the closed files show at once.

use std::sync::Arc;

use gpui::{
    DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, ScrollHandle,
    Subscription, Task,
};
use ui::prelude::*;

use super::file_picker_rows::{
    LABEL_GAP, LABEL_H, LIST_PAD, ROW_H, count_text, is_cut, render_footer, render_head,
    render_note, render_row,
};
use super::file_picker_rules::{FileGroup, FileRow, Newest, file_rows, parse_query};
use crate::app::dashboard::Dashboard;
use crate::components::dialog::{DialogLayer, DialogSize, DialogView};
use crate::components::form::text_editor;
use crate::components::icons::icon_path;
use crate::components::scrollbars::scroll_area;
use crate::text_view::text_box::{TextBox, TextEvent};

/// Rows shown at once before the list scrolls.
const MAX_SHOWN: usize = 12;
/// The daemon lists this many files at most.
const LISTED_MAX: usize = 200_000;
/// A longer list is ranked off the UI thread; a shorter one at once, with no frame of old rows.
const RANK_AT_ONCE: usize = 2_000;

pub const LOADING: &str = "Loading files\u{2026}";
pub const FAILED: &str = "Could not list the files.";
pub const NO_MATCH: &str = "No file matches.";
pub const NO_RECENT: &str = "Type a file name.";
pub const TRUNCATED: &str = "Only the first 200000 files are listed.";
pub const PLACEHOLDER: &str = "Search files by name";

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
    for (line, item) in items.iter().enumerate() {
        match item {
            Item::Label(_) if line == 0 => height += LABEL_H,
            Item::Label(_) => height += LABEL_GAP + LABEL_H,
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
        let files = match kept {
            Some(kept) => Listed::Ready(kept),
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
            shown: 0,
            enter_waits: false,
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
    /// The ranking whose rows are on screen.
    shown: u64,
    /// Enter came while a ranking ran: the first row of its rows opens when they show.
    enter_waits: bool,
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
        let (task, kept) = (self.task_id.clone(), Arc::clone(&list));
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
        self.shown = ranking;
        self.rows = rows;
        self.items = list_items(&self.rows, self.truncated);
        self.active = 0;
        self.scroll.scroll_to_item(0);
        cx.notify();
        if std::mem::take(&mut self.enter_waits) {
            self.pick_row(0, cx);
        }
    }

    /// Enter: the selected row, or the first row of the ranking that runs.
    fn submit_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.newest.is_newest(self.shown) {
            self.pick(self.active, window, cx);
        } else {
            self.enter_waits = true;
        }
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

    fn pick(&mut self, index: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.pick_row(index, cx);
    }

    fn pick_row(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index).cloned() else {
            return;
        };
        cx.emit(DismissEvent);
        let (dashboard, task) = (self.dashboard.clone(), self.task_id.clone());
        cx.defer(move |cx| {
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
            "enter" => self.submit_active(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn render_items(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.items
            .iter()
            .enumerate()
            .filter_map(|(line, item)| match item {
                Item::Label(group) => {
                    let count = self.rows.iter().filter(|row| row.group == *group).count();
                    let count = count_text(count, is_cut(&self.rows, *group));
                    Some(render_head(*group, count, line == 0, cx))
                }
                Item::Row(index) => {
                    let index = *index;
                    let row = self.rows.get(index)?;
                    let pick = cx.listener(move |this, _, window, cx| this.pick(index, window, cx));
                    let line = render_row(index, row, index == self.active, cx).on_click(pick);
                    Some(line.into_any_element())
                }
                Item::Truncated => Some(render_note(TRUNCATED, cx)),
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
        self.submit_active(window, cx);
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
            .text_size(rems_from_px(14.0_f32))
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
        let header = div()
            .p(rems_from_px(8.0_f32))
            .border_b_1()
            .border_color(colors.border_variant)
            .child(field);
        let lines = self.render_items(cx);
        let list = (!lines.is_empty()).then(|| {
            let list = v_flex()
                .id("file-picker-rows")
                .px(rems_from_px(LIST_PAD))
                .max_h(rems_from_px(shown_height(&self.items)))
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(lines);
            div()
                .py(rems_from_px(LIST_PAD))
                .child(scroll_area(list, &self.scroll, window, cx))
        });
        // No title bar; the footer carries the key and pattern hints.
        let frame = v_flex()
            .w_full()
            .overflow_hidden()
            .elevation_3(cx)
            .rounded(px(10.))
            .child(header)
            .children(list)
            .children(note)
            .child(render_footer(cx));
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
