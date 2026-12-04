//! Open a file by name (Mod+P, T-0402): a dialog that lists the files of the task's worktree,
//! narrowed as you type (`file_picker_rules.rs`). Up and Down move, Enter or a click opens the
//! file in the editor tab; `name:120:5` also puts the cursor on that line and column. The list
//! comes from the daemon once per task and is kept until the workspace changes
//! (`workspace.dirty`); the open and the closed files show at once.

use std::rc::Rc;

use gpui::{
    DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, ScrollStrategy,
    Subscription, UniformListScrollHandle, uniform_list,
};
use ui::{ListItem, ListItemSpacing, prelude::*};

use super::file_icon_view::file_icon;
use super::file_picker_rules::{FileRow, file_rows};
use crate::app::dashboard::Dashboard;
use crate::components::dialog::{DialogFrame, DialogLayer, DialogSize, DialogView};
use crate::components::form::{input_box, text_editor};
use crate::git::change_rules::split_path;
use crate::text_view::text_box::{TextBox, TextEvent};

/// Rows shown at once before the list scrolls.
const MAX_SHOWN: f32 = 12.;

pub const LOADING: &str = "Loading files\u{2026}";
pub const FAILED: &str = "Could not list the files.";
pub const NO_MATCH: &str = "No file matches.";
pub const NO_RECENT: &str = "Type a file name.";

/// The files of the worktree, as the daemon lists them.
enum Listed {
    Loading,
    Failed,
    Ready(Rc<Vec<String>>),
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
        let input = text_editor("Open a file by name", None, window, cx);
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
        let mut picker = FilePicker {
            dashboard,
            task_id,
            input,
            files: kept.map_or(Listed::Loading, Listed::Ready),
            recent,
            rows: Vec::new(),
            active: 0,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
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
    active: usize,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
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
                    Ok(list) => this.keep(Rc::new(list.files), mark, cx),
                    Err(_) => Listed::Failed,
                };
                this.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The task keeps the list for the next Mod+P, until its workspace changes.
    fn keep(&self, list: Rc<Vec<String>>, mark: u64, cx: &mut Context<Self>) -> Listed {
        let (task, kept) = (self.task_id.clone(), list.clone());
        self.dashboard.update(cx, |dashboard, _| {
            dashboard.files.keep_file_list(&task, kept, mark)
        });
        Listed::Ready(list)
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.input.text(cx);
        let files: &[String] = match &self.files {
            Listed::Ready(files) => files.as_slice(),
            _ => &[],
        };
        self.rows = file_rows(files, &self.recent, &query);
        self.active = 0;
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
        self.scroll
            .scroll_to_item(self.active, ScrollStrategy::Nearest);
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

    fn render_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.rows.is_empty() {
            return None;
        }
        let (rows, active) = (self.rows.clone(), self.active);
        let shown = (rows.len() as f32).min(MAX_SHOWN);
        Some(
            uniform_list(
                "file-picker-rows",
                rows.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|index| Some((index, rows.get(index)?)))
                        .map(|(index, row)| this.render_row(index, row, index == active, cx))
                        .collect()
                }),
            )
            .track_scroll(&self.scroll)
            .h(rems_from_px(28. * shown))
            .into_any_element(),
        )
    }

    fn render_row(
        &self,
        index: usize,
        row: &FileRow,
        active: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (folder, name) = split_path(&row.path);
        ListItem::new(("file-picker-row", index))
            .inset(true)
            .spacing(ListItemSpacing::Sparse)
            .toggle_state(active)
            .on_click(cx.listener(move |this, _, window, cx| this.pick(index, window, cx)))
            .child(
                h_flex()
                    .min_w_0()
                    .gap_2()
                    .child(file_icon(&row.path, cx))
                    .child(Label::new(name.to_owned()).size(LabelSize::Small))
                    .child(
                        Label::new(folder.trim_end_matches('/').to_owned())
                            .size(LabelSize::XSmall)
                            .color(Color::Muted)
                            .truncate(),
                    ),
            )
            .into_any_element()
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
        DialogSize::Medium
    }

    fn tab_ring(&self, cx: &App) -> Vec<FocusHandle> {
        vec![self.input.focus_handle(cx)]
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pick(self.active, window, cx);
    }
}

impl Render for FilePicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let note = self.note(cx).map(|text| {
            div()
                .py_2()
                .child(Label::new(text).size(LabelSize::Small).color(Color::Muted))
        });
        let frame = DialogFrame::new(
            "Open a file",
            cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
        )
        .body_padded()
        .child(input_box(&self.input, cx))
        .children(self.render_list(cx))
        .children(note);
        div()
            .key_context("Dialog")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::on_key))
            .child(frame)
    }
}
