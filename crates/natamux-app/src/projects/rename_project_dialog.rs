//! The Rename project dialog (project menu, ui-spec "Group (repo)"): one Name field. Only the
//! name changes; the id, the folder and the branches stay. Enter and Mod+Enter save. On an error
//! the dashboard toasts the daemon's message and the dialog keeps the text.

use gpui::{
    DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, Subscription,
};
use natamux_proto::projects::repo::Repo;
use ui::prelude::*;

use crate::app::dashboard::Dashboard;
use crate::components::button_style::busy;
use crate::components::dialog::{
    DialogFrame, DialogLayer, DialogSize, DialogView, cancel_button, primary_button,
};
use crate::components::form::text_editor;
use crate::text_view::text_box::{TextBox, TextEvent};

/// The daemon's limit, in UTF-16 units as its check counts them.
const NAME_LIMIT: usize = 100;

/// The name to save, or None when there is nothing to save: empty, too long or unchanged.
pub fn new_name(draft: &str, current: &str) -> Option<String> {
    let name = draft.trim();
    let fits = !name.is_empty() && name.encode_utf16().count() <= NAME_LIMIT;
    (fits && name != current).then(|| name.to_owned())
}

/// Opens the dialog with the current name selected.
pub fn open(dashboard: &Entity<Dashboard>, repo: Repo, window: &mut Window, cx: &mut App) {
    let dashboard = dashboard.clone();
    let dialog = cx.new(|cx| RenameProjectDialog::new(repo, dashboard, window, cx));
    let field = dialog.read(cx).name.clone();
    DialogLayer::open(dialog, window, cx);
    field.select_all(window, cx);
    window.focus(&field.focus_handle(cx), cx);
}

pub struct RenameProjectDialog {
    repo: Repo,
    dashboard: Entity<Dashboard>,
    name: TextBox,
    busy: bool,
    focus: FocusHandle,
    cancel_focus: FocusHandle,
    submit_focus: FocusHandle,
    _edits: Subscription,
}

impl RenameProjectDialog {
    fn new(
        repo: Repo,
        dashboard: Entity<Dashboard>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = text_editor("", None, window, cx);
        name.set_text(repo.name.clone(), window, cx);
        let edits = name.subscribe(cx, |_, _, event, cx| {
            if event == TextEvent::Edited {
                cx.notify();
            }
        });
        RenameProjectDialog {
            repo,
            dashboard,
            name,
            busy: false,
            focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            submit_focus: cx.focus_handle(),
            _edits: edits,
        }
    }

    fn to_save(&self, cx: &App) -> Option<String> {
        new_name(&self.name.text(cx), &self.repo.name)
    }
}

impl EventEmitter<DismissEvent> for RenameProjectDialog {}

impl Focusable for RenameProjectDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DialogView for RenameProjectDialog {
    fn size(&self) -> DialogSize {
        DialogSize::Small
    }

    fn tab_ring(&self, cx: &App) -> Vec<FocusHandle> {
        vec![
            self.name.focus_handle(cx),
            self.cancel_focus.clone(),
            self.submit_focus.clone(),
        ]
    }

    fn busy(&self, _: &App) -> bool {
        self.busy
    }

    fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.to_save(cx).filter(|_| !self.busy) else {
            return;
        };
        self.busy = true;
        let id = self.repo.id.clone();
        let written = self
            .dashboard
            .update(cx, |dashboard, cx| dashboard.rename_repo(&id, &name, cx));
        cx.spawn(async move |this, cx| {
            let result = written.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                if result.is_ok() {
                    cx.emit(DismissEvent);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

impl Render for RenameProjectDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let off = self.to_save(cx).is_none();
        let field = v_flex()
            .gap_1()
            .child(
                Label::new("Name")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .child(
                div()
                    .h(rems_from_px(32.0_f32))
                    .px(rems_from_px(10.0_f32))
                    .flex()
                    .items_center()
                    .rounded(rems_from_px(6.0_f32))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.editor_background)
                    // Enter saves too; Mod+Enter is the dialog layer's.
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        let held = &event.keystroke.modifiers;
                        if event.keystroke.key == "enter" && !held.modified() {
                            cx.stop_propagation();
                            this.submit(window, cx);
                        }
                    }))
                    .child(self.name.clone()),
            )
            .child(
                Label::new("Only the name changes. The folder and existing branches stay.")
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            );
        let on_close = cx.listener(|_, _, _, cx| cx.emit(DismissEvent));
        let frame = DialogFrame::new("Rename project", on_close)
            .footer(cancel_button(
                "Cancel",
                &self.cancel_focus,
                cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
            ))
            .footer(busy(
                primary_button(
                    "Rename",
                    &self.submit_focus,
                    off || self.busy,
                    cx.listener(|this, _, window, cx| this.submit(window, cx)),
                ),
                self.busy,
            ))
            .child(field);
        div()
            .key_context("Dialog")
            .track_focus(&self.focus)
            .child(frame)
    }
}

#[cfg(test)]
#[path = "rename_project_dialog_tests.rs"]
mod tests;
