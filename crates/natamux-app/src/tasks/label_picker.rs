//! The label picker (T-0466): the labels as chips with ×, a text box, and the type-ahead of every
//! label the app knows, with a Create row for a new name. Enter or a comma adds a label, Backspace
//! in an empty box removes the last one. Inline in the Add task dialog and the edit form, whose
//! owner saves; as a popover from `Labels…` of the row menus, where each change saves at once and
//! a colour row sets the colour of the picked label on every task.

use gpui::{
    DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, KeystrokeEvent,
    MouseButton, Point, ScrollHandle, Subscription, point,
};
use natamux_core::tasks::task::normalise_labels;
use natamux_proto::tasks::task::{Task, TaskChanges};
use ui::prelude::*;

use super::label_picker_parts::{
    FIELD_HEIGHT, FIELD_PAD_X, FIELD_RADIUS, LIST_MAX_HEIGHT, colour_row, picker_chip,
    suggestion_row,
};
use super::label_picker_rules::{
    Suggestion, add_label, enter_choice, remove_label, split_typed, step, suggestions, swap_labels,
};
use super::task_rules::all_labels;
use crate::app::dashboard::Dashboard;
use crate::components::form::text_editor;
use crate::components::popup_layer::PopupLayer;
use crate::components::settings_card::error_line;
use crate::text_view::code_jump::NameAnchor;
use crate::text_view::text_box::{TextBox, TextEvent};

/// The popover's width, in px.
const POPOVER_WIDTH: f32 = 300.0;

/// The `label-picker` shot: the popover of the fake's task with five labels.
const SHOT_TASK: &str = "T-0141";

/// Opens the popover of `task` at the pointer: the row menu item that opened it was there.
pub fn open(dashboard: &Entity<Dashboard>, task: &Task, window: &mut Window, cx: &mut App) {
    let at = window.mouse_position();
    open_at(dashboard, task, at, None, window, cx);
}

/// The `label-picker` shot: the popover with `ui` picked for the colour row.
pub fn open_shot(dashboard: &Entity<Dashboard>, window: &mut Window, cx: &mut App) {
    let Some(task) = dashboard.read(cx).data.task(SHOT_TASK).cloned() else {
        return;
    };
    let at = point(px(360.), px(120.));
    open_at(dashboard, &task, at, Some("ui".into()), window, cx);
}

fn open_at(
    dashboard: &Entity<Dashboard>,
    task: &Task,
    at: Point<Pixels>,
    picked: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let dashboard = dashboard.clone();
    let id = Some(task.id.clone());
    let picker = cx.new(|cx| {
        let mut picker = LabelPicker::new(dashboard, &task.labels, id, window, cx);
        picker.picked = picked;
        picker
    });
    let anchor = NameAnchor {
        below: at,
        above: at,
    };
    PopupLayer::open(picker, Some(anchor), window, cx);
}

pub struct LabelPicker {
    dashboard: Entity<Dashboard>,
    labels: Vec<String>,
    input: TextBox,
    /// The task the popover saves to at each change. None inline: the dialog or the form saves.
    task_id: Option<String>,
    /// The chip the colour row sets; the first chip when None or removed.
    picked: Option<String>,
    highlight: usize,
    /// The arrow keys moved the highlight since the last edit.
    moved: bool,
    /// Esc closed the list; focus or typing opens it again.
    list_open: bool,
    error: Option<String>,
    scroll: ScrollHandle,
    _subscriptions: [Subscription; 3],
}

impl EventEmitter<DismissEvent> for LabelPicker {}

/// The text box has the focus, so the popover layer and the dialogs see it as inside.
impl Focusable for LabelPicker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl LabelPicker {
    pub fn new(
        dashboard: Entity<Dashboard>,
        labels: &[String],
        task_id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let labels = normalise_labels(labels);
        let input = text_editor(placeholder(&labels), None, window, cx);
        let edits = input.subscribe_in(
            window,
            cx,
            |this, text_box, event, window, cx| match event {
                TextEvent::Edited => this.edited(text_box, window, cx),
                TextEvent::Blurred => cx.notify(),
                _ => {}
            },
        );
        let focus = input.focus_handle(cx);
        let focused = cx.on_focus_in(&focus, window, |this: &mut Self, _, cx| {
            this.list_open = true;
            cx.notify();
        });
        LabelPicker {
            dashboard,
            labels,
            input,
            task_id,
            picked: None,
            highlight: 0,
            moved: false,
            list_open: true,
            error: None,
            scroll: ScrollHandle::new(),
            _subscriptions: [edits, focused, watch_backspace(cx)],
        }
    }

    /// The labels to preview: the chips, and a valid name still typed in the box.
    pub fn labels(&self, cx: &App) -> Vec<String> {
        add_label(&self.labels, &self.input.text(cx)).unwrap_or_else(|_| self.labels.clone())
    }

    /// The labels to save, or why the typed text cannot be one. Empty text is not an error.
    pub fn checked_labels(&self, cx: &App) -> Result<Vec<String>, String> {
        add_label(&self.labels, &self.input.text(cx)).map_err(|error| error.message())
    }

    /// `checked_labels` for a save. On an error the box shows it and keeps the focus, so the
    /// typed text is fixed, not lost.
    pub fn labels_to_save(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<String>> {
        match self.checked_labels(cx) {
            Ok(labels) => Some(labels),
            Err(error) => {
                self.error = Some(error);
                let focus = self.input.focus_handle(cx);
                window.focus(&focus, cx);
                cx.notify();
                None
            }
        }
    }

    /// Add task went from a template with the labels `old` to one with `new`.
    pub fn swap_template(
        &mut self,
        old: &[String],
        new: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_labels(swap_labels(&self.labels, old, new), window, cx);
    }

    /// The text box, for the edit form's flow tests.
    #[cfg(test)]
    pub fn input_box(&self) -> &TextBox {
        &self.input
    }

    #[cfg(test)]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The rows of the type-ahead for what is typed now.
    pub fn rows(&self, cx: &App) -> Vec<Suggestion> {
        let known = all_labels(&self.dashboard.read(cx).data.tasks);
        suggestions(&known, &self.labels, &self.input.text(cx))
    }

    /// The `add-task-labels` and `label-picker` shots: these chips, `typed` in the box, focused.
    pub fn fill_for_shot(
        &mut self,
        labels: &[&str],
        typed: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_labels(normalise_labels(labels), window, cx);
        self.input.set_text(typed, window, cx);
        let focus = self.input.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    fn edited(&mut self, text_box: &TextBox, window: &mut Window, cx: &mut Context<Self>) {
        let text = text_box.text(cx);
        self.highlight = 0;
        self.moved = false;
        self.list_open = true;
        self.scroll.scroll_to_item(0);
        if let Some((names, rest)) = split_typed(&text) {
            self.error = None;
            let mut labels = self.labels.clone();
            for name in names {
                match add_label(&labels, &name) {
                    Ok(next) => labels = next,
                    Err(error) => self.error = Some(error.message()),
                }
            }
            self.set_labels(labels, window, cx);
            // No comma is left, so this edit does not split again.
            text_box.set_text(rest, window, cx);
            return;
        }
        if !text.is_empty() {
            self.error = None;
        }
        cx.notify();
    }

    fn add(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        match add_label(&self.labels, name) {
            Ok(labels) => {
                self.error = None;
                self.picked = labels.last().cloned();
                self.set_labels(labels, window, cx);
                self.input.clear(window, cx);
            }
            Err(error) => {
                self.error = Some(error.message());
                cx.notify();
            }
        }
    }

    fn remove_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(last) = self.labels.last().cloned() {
            self.remove(&last, window, cx);
        }
    }

    fn remove(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        let labels = remove_label(&self.labels, name);
        self.set_labels(labels, window, cx);
    }

    fn set_labels(&mut self, labels: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if labels != self.labels {
            self.show_labels(labels, window, cx);
            self.save(window, cx);
        }
        cx.notify();
    }

    fn show_labels(&mut self, labels: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.labels = labels;
        let hint = placeholder(&self.labels);
        self.input.set_placeholder(hint, window, cx);
    }

    /// The popover saves each change (`PATCH /tasks/:id`); the dashboard toasts a failure, and
    /// the chips go back to what the task holds, so they never show labels that were not saved.
    fn save(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.task_id.clone() else {
            return;
        };
        let changes = TaskChanges {
            labels: Some(self.labels.clone()),
            ..TaskChanges::default()
        };
        let written = self
            .dashboard
            .update(cx, |dashboard, cx| dashboard.update_task(&id, changes, cx));
        cx.spawn_in(window, async move |this, cx| {
            if written.await.is_ok() {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                let stored = this
                    .dashboard
                    .read(cx)
                    .data
                    .task(&id)
                    .map(|task| task.labels.clone());
                if let Some(stored) = stored {
                    this.show_labels(normalise_labels(&stored), window, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn pick(&mut self, name: &str, cx: &mut Context<Self>) {
        self.picked = Some(name.to_string());
        cx.notify();
    }

    /// The chip the colour row sets now.
    fn picked(&self) -> Option<String> {
        match &self.picked {
            Some(name) if self.labels.contains(name) => Some(name.clone()),
            _ => self.labels.first().cloned(),
        }
    }

    fn list_shown(&self, window: &Window, cx: &App) -> bool {
        self.list_open && self.input.is_focused(window, cx)
    }

    /// The list is on screen: open, focused and with rows.
    pub fn list_visible(&self, window: &Window, cx: &App) -> bool {
        self.list_shown(window, cx) && !self.rows(cx).is_empty()
    }

    /// Esc. A dialog's key layer takes Esc before the key listener below, so a dialog asks here
    /// first (`DialogView::cancel`). True: the list was on screen and is now closed.
    pub fn close_list(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.list_visible(window, cx) {
            return false;
        }
        self.list_open = false;
        cx.notify();
        true
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        // Mod+Enter belongs to the dialog or the form; an input method keeps its own keys.
        if keys.modifiers.modified() || self.input.is_composing(window, cx) {
            return;
        }
        let typed = self.input.text(cx);
        match keys.key.as_str() {
            "enter" => {
                let rows = self.rows(cx);
                // Nothing to add: Enter goes on to the dialog or the form.
                if let Some(name) = enter_choice(&rows, self.highlight, &typed, self.moved) {
                    cx.stop_propagation();
                    self.add(&name, window, cx);
                }
            }
            "down" | "up" if self.list_shown(window, cx) => {
                cx.stop_propagation();
                let count = self.rows(cx).len();
                self.highlight = step(self.highlight, count, keys.key == "down");
                self.moved = true;
                self.scroll.scroll_to_item(self.highlight);
                cx.notify();
            }
            // The popover closes on Esc before this, a dialog calls `close_list`; inline (the edit
            // form) it closes the list here.
            "escape" if self.close_list(window, cx) => cx.stop_propagation(),
            _ => {}
        }
    }

    /// The chips and the text box, in a box that wraps.
    fn render_field(&self, focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let picked = self.task_id.as_ref().and(self.picked());
        let mut chips = Vec::new();
        for name in &self.labels {
            let pick = name.clone();
            let gone = name.clone();
            chips.push(picker_chip(
                name,
                picked.as_ref() == Some(name),
                cx.listener(move |this, _, _, cx| this.pick(&pick, cx)),
                cx.listener(move |this, _, window, cx| this.remove(&gone, window, cx)),
                cx,
            ));
        }
        let focus = self.input.focus_handle(cx);
        let colors = cx.theme().colors();
        let border = if focused {
            colors.border_focused
        } else {
            colors.border
        };
        h_flex()
            .w_full()
            .flex_wrap()
            .min_h(rems_from_px(FIELD_HEIGHT))
            .px(rems_from_px(FIELD_PAD_X))
            .py(rems_from_px(4.0_f32))
            .gap(rems_from_px(5.0_f32))
            .rounded(rems_from_px(FIELD_RADIUS))
            .border_1()
            .border_color(border)
            .bg(colors.editor_background)
            .cursor_text()
            // A click beside the chips types in the box.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx);
            })
            .children(chips)
            .child(
                div()
                    .flex_1()
                    .min_w(rems_from_px(90.0_f32))
                    .child(self.input.clone()),
            )
            .into_any_element()
    }

    /// The type-ahead: at most 8 rows show, the rest scroll.
    fn render_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let rows = self.rows(cx);
        if rows.is_empty() {
            return None;
        }
        let highlight = self.highlight.min(rows.len() - 1);
        let mut items = Vec::new();
        for (at, row) in rows.into_iter().enumerate() {
            let name = row.name().to_string();
            let add = cx.listener(move |this, _, window, cx| this.add(&name, window, cx));
            items.push(suggestion_row(&row, at == highlight, add, cx));
        }
        let colors = cx.theme().colors();
        let list = v_flex()
            .id("label-suggestions")
            .w_full()
            .max_h(rems_from_px(LIST_MAX_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .p(rems_from_px(4.0_f32))
            .rounded(rems_from_px(8.0_f32))
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .children(items);
        Some(list.into_any_element())
    }

    fn set_colour(&mut self, name: &str, index: Option<usize>, cx: &mut Context<Self>) {
        self.dashboard.update(cx, |dashboard, cx| {
            dashboard.set_label_color(name, index, cx)
        });
        cx.notify();
    }

    fn render_colours(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let name = self.picked()?;
        let set = name.clone();
        let reset = name.clone();
        let overridden = self
            .dashboard
            .read(cx)
            .view()
            .label_colors
            .contains_key(&name);
        let on_swatch =
            cx.listener(move |this, index: &usize, _, cx| this.set_colour(&set, Some(*index), cx));
        let on_reset = cx.listener(move |this, _, _, cx| this.set_colour(&reset, None, cx));
        Some(colour_row(&name, overridden, on_swatch, on_reset, cx))
    }
}

/// Backspace in the empty box removes the last chip. The box binds Backspace as an action, which
/// runs before key listeners, so the key is caught before the bindings.
fn watch_backspace(cx: &mut Context<LabelPicker>) -> Subscription {
    let picker = cx.weak_entity();
    cx.intercept_keystrokes(move |event: &KeystrokeEvent, window, cx| {
        let keys = &event.keystroke;
        if keys.key != "backspace" || keys.modifiers.modified() {
            return;
        }
        let Some(picker) = picker.upgrade() else {
            return;
        };
        let input = picker.read(cx).input.clone();
        let empty = input.text(cx).is_empty();
        if !empty || !input.is_focused(window, cx) || input.is_composing(window, cx) {
            return;
        }
        cx.stop_propagation();
        picker.update(cx, |picker, cx| picker.remove_last(window, cx));
    })
}

/// The box's hint shows only while there are no chips.
fn placeholder(labels: &[String]) -> &'static str {
    if labels.is_empty() {
        "Add labels\u{2026}"
    } else {
        ""
    }
}

impl Render for LabelPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.input.is_focused(window, cx);
        let field = self.render_field(focused, cx);
        let list = if self.list_shown(window, cx) {
            self.render_list(cx)
        } else {
            None
        };
        let popover = self.task_id.is_some();
        let colours = if popover {
            self.render_colours(cx)
        } else {
            None
        };
        let body = v_flex()
            .w_full()
            .gap(rems_from_px(4.0_f32))
            .on_key_down(cx.listener(Self::key_down))
            .child(field)
            .children(list)
            .children(self.error.clone().map(error_line))
            .children(colours);
        if !popover {
            return body.into_any_element();
        }
        div()
            .w(rems_from_px(POPOVER_WIDTH))
            .p(rems_from_px(6.0_f32))
            .elevation_2(cx)
            .rounded(rems_from_px(8.0_f32))
            .text_size(rems_from_px(13.0_f32))
            .child(body)
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "label_picker_tests.rs"]
mod tests;
