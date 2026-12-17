//! The edit form of the details panel (`features/tasks/TaskEditForm.tsx`): title, notes, priority,
//! labels (the label picker, T-0466), the tasks it waits for and the model. Save (Mod+Enter from
//! any field) makes `PATCH /tasks/:id`; Cancel and a save close it.

use gpui::{ClickEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent};
use natamux_core::tasks::task::normalise_labels;
use natamux_proto::tasks::task::{TASK_PRIORITIES, Task, TaskChanges};
use ui::{ContextMenu, prelude::*};

use super::edit_rules::parse_task_ids;
use super::label_picker::LabelPicker;
use crate::app::dashboard::Dashboard;
use crate::components::button_style::{action_button, busy, key_hint, quiet_button};
use crate::components::form::{field, input_box, text_editor};
use crate::components::menu::{MenuLayer, pick_entry};
use crate::components::settings_card::error_line;
use crate::text_view::text_box::TextBox;
use crate::workspaces::new_workspace_rules::model_error;

/// The form is done: saved or cancelled.
pub struct Saved;

pub struct EditForm {
    task: Task,
    dashboard: Entity<Dashboard>,
    title: TextBox,
    notes: TextBox,
    labels: Entity<LabelPicker>,
    /// The picker's text box, for the flow tests.
    #[cfg(test)]
    labels_box: TextBox,
    depends_on: TextBox,
    model: TextBox,
    priority: String,
    busy: bool,
    priority_focus: FocusHandle,
}

impl EventEmitter<Saved> for EditForm {}

fn filled(
    text: &str,
    placeholder: &str,
    lines: Option<(usize, usize)>,
    window: &mut Window,
    cx: &mut App,
) -> TextBox {
    let editor = text_editor(placeholder, lines, window, cx);
    editor.set_text(text, window, cx);
    editor
}

impl EditForm {
    pub fn new(
        task: Task,
        dashboard: Entity<Dashboard>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = filled(&task.title, "", None, window, cx);
        let notes = filled(&task.description, "", Some((8, 20)), window, cx);
        let picker = dashboard.clone();
        let labels = cx.new(|cx| LabelPicker::new(picker, &task.labels, None, window, cx));
        #[cfg(test)]
        let labels_box = labels.read(cx).input_box().clone();
        let depends_on = filled(
            &task.depends_on.join(", "),
            "T-0001, T-0002",
            None,
            window,
            cx,
        );
        let model = filled(
            task.model.as_deref().unwrap_or_default(),
            "Agent default",
            None,
            window,
            cx,
        );
        EditForm {
            priority: task.priority.clone(),
            task,
            dashboard,
            title,
            notes,
            labels,
            #[cfg(test)]
            labels_box,
            depends_on,
            model,
            busy: false,
            priority_focus: cx.focus_handle(),
        }
    }

    /// The title is focused and selected, as the web's form does on mount.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.title.focus_handle(cx);
        window.focus(&handle, cx);
        self.title.select_all(window, cx);
    }

    /// Title, notes, the labels' box and the tasks it waits for, for the flow tests.
    #[cfg(test)]
    pub fn boxes(&self) -> Vec<TextBox> {
        vec![
            self.title.clone(),
            self.notes.clone(),
            self.labels_box.clone(),
            self.depends_on.clone(),
        ]
    }

    fn text(editor: &TextBox, cx: &App) -> String {
        editor.text(cx)
    }

    /// The labels to send, or None when they are the task's own: the daemon limits what a task
    /// may hold, so an untouched list must not be sent back and rejected.
    fn changed_labels(&self, picked: &[String]) -> Option<Vec<String>> {
        let picked = normalise_labels(picked);
        (picked != normalise_labels(&self.task.labels)).then_some(picked)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = Self::text(&self.title, cx).trim().to_owned();
        let model = Self::text(&self.model, cx).trim().to_owned();
        if title.is_empty() || model_error(&model).is_some() || self.busy {
            return;
        }
        let picked = self
            .labels
            .update(cx, |labels, cx| labels.labels_to_save(window, cx));
        let Some(picked) = picked else {
            return;
        };
        self.busy = true;
        let changes = TaskChanges {
            title: Some(title),
            description: Some(Self::text(&self.notes, cx)),
            priority: Some(self.priority.clone()),
            labels: self.changed_labels(&picked),
            depends_on: Some(parse_task_ids(&Self::text(&self.depends_on, cx))),
            // Empty clears it.
            model: Some(model),
        };
        let id = self.task.id.clone();
        let written = self
            .dashboard
            .update(cx, |dashboard, cx| dashboard.update_task(&id, changes, cx));
        cx.spawn(async move |this, cx| {
            let saved = written.await.is_ok();
            this.update(cx, |this, cx| {
                this.busy = false;
                if saved {
                    cx.emit(Saved);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn open_priority(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.priority.clone();
        let this = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, move |menu, _, _| {
            TASK_PRIORITIES.into_iter().fold(menu, |menu, priority| {
                let this = this.clone();
                let entry = pick_entry(capitalized(priority), "diamond", priority == picked);
                menu.item(entry.handler(move |_, cx| {
                    this.update(cx, |this, cx| {
                        this.priority = priority.to_owned();
                        cx.notify();
                    })
                    .ok();
                }))
            })
        });
        MenuLayer::open(menu, event.position(), window, cx);
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

impl Render for EditForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let blank = Self::text(&self.title, cx).trim().is_empty();
        let model_error = model_error(&Self::text(&self.model, cx));
        let priority = Button::new("edit-priority", capitalized(&self.priority))
            .style(ButtonStyle::Outlined)
            .full_width()
            .end_icon(Icon::new(IconName::ChevronDown).size(IconSize::Small))
            .track_focus(&self.priority_focus)
            .on_click(cx.listener(|this, event, window, cx| this.open_priority(event, window, cx)));
        let off = self.busy || blank || model_error.is_some();
        let save = busy(action_button("edit-save", "Save"), self.busy)
            .key_binding(key_hint("mod-enter", off))
            .disabled(off)
            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)));
        v_flex()
            .id(SharedString::from(format!("edit-{}", self.task.id)))
            .key_context("NatamuxEdit")
            // Mod+Enter saves from any field.
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let held = &event.keystroke.modifiers;
                if event.keystroke.key == "enter" && held.secondary() {
                    cx.stop_propagation();
                    this.save(window, cx);
                }
            }))
            .child(
                v_flex()
                    .p_3()
                    .gap_3()
                    .child(field("Title", input_box(&self.title, cx)))
                    .child(field("Notes (markdown)", input_box(&self.notes, cx)))
                    .child(field("Priority", priority))
                    .child(field("Labels", self.labels.clone()))
                    .child(field(
                        "Waits for tasks (ids, comma separated)",
                        input_box(&self.depends_on, cx),
                    ))
                    .child(field(
                        "Model, passed to the task's agent as --model",
                        input_box(&self.model, cx),
                    ))
                    .children(model_error.map(error_line)),
            )
            .child(
                h_flex()
                    .min_h(rems_from_px(52.0_f32))
                    .flex_wrap()
                    .px_3()
                    .gap_2()
                    .justify_end()
                    .border_t_1()
                    .border_color(cx.theme().colors().border_variant)
                    .child(
                        quiet_button("edit-cancel", "Cancel")
                            .key_binding(key_hint("escape", false))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Saved))),
                    )
                    .child(save),
            )
    }
}

#[cfg(test)]
#[path = "edit_form_tests.rs"]
mod tests;
