//! The Send back dialog (docs/ui-spec.md 4.14, `features/stages/SendBackDialog.tsx`): the stage to
//! go back to and what should change. Send back (Mod+Enter) makes `POST /tasks/:id/stage` with
//! `reopen`, or, when the task has draft comments and the stage reads them,
//! `POST /tasks/:id/review-comments/send-back`; the dialog closes only when the daemon took it.

use gpui::{ClickEvent, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable};
use natamux_proto::stages::actions::{StageAction, StageActionInput};
use natamux_proto::stages::progress::StageProgress;
use natamux_proto::stages::schema::StageKind;
use natamux_proto::tasks::task::Task;
use ui::{ContextMenu, Tooltip, prelude::*};

use super::send_back_rules::{default_send_back_to, drafts_note, earlier_stages, send_back_reason};
use crate::app::dashboard::Dashboard;
use crate::components::button_style::busy;
use crate::components::dialog::{
    DialogFrame, DialogLayer, DialogView, cancel_button, primary_button,
};
use crate::components::form::{field, input_box, text_editor};
use crate::components::menu::{MenuLayer, pick_entry};
use crate::git::review_rules::{draft_count, send_back_label};
use crate::text_view::text_box::TextBox;

const FAILED: &str = "Could not send the task back.";

/// Opens the dialog for `stage` of `task`, with the stages it can go back to.
pub fn open(
    dashboard: &Entity<Dashboard>,
    task: &Task,
    stage: &str,
    progress: &[StageProgress],
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<SendBackDialog>> {
    let entry = progress.iter().find(|entry| entry.stage == stage)?;
    let earlier = earlier_stages(progress);
    let to = default_send_back_to(&earlier, entry).to_owned();
    let options: Vec<(String, String)> = earlier
        .iter()
        .map(|entry| (entry.stage.clone(), entry.name.clone()))
        .collect();
    let readers = earlier
        .iter()
        .filter(|entry| entry.kind == StageKind::Agent)
        .map(|entry| entry.stage.clone())
        .collect();
    let dashboard = dashboard.clone();
    let task_id = task.id.clone();
    let dialog = cx.new(|cx| {
        let reason = text_editor(
            "Add the error cases for an empty list.",
            Some((4, 8)),
            window,
            cx,
        );
        SendBackDialog {
            dashboard,
            task_id,
            options,
            readers,
            to,
            drafts: None,
            reason,
            busy: false,
            focus: cx.focus_handle(),
            pick_focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle(),
            submit_focus: cx.focus_handle(),
        }
    });
    dialog.update(cx, |dialog, cx| dialog.read_drafts(true, cx));
    let field_focus = dialog.read(cx).reason.focus_handle(cx);
    DialogLayer::open(dialog.clone(), window, cx);
    window.focus(&field_focus, cx);
    Some(dialog)
}

pub struct SendBackDialog {
    dashboard: Entity<Dashboard>,
    task_id: String,
    /// The earlier stages as (id, name).
    options: Vec<(String, String)>,
    /// The ones an agent works on: they get the reason, and so the comments.
    readers: Vec<String>,
    to: String,
    /// The task's draft comments; None until they are read, and nothing is sent before.
    drafts: Option<usize>,
    reason: TextBox,
    busy: bool,
    focus: FocusHandle,
    pick_focus: FocusHandle,
    cancel_focus: FocusHandle,
    submit_focus: FocusHandle,
}

impl SendBackDialog {
    /// `--shot send-back` types a reason.
    pub fn set_reason(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.reason.set_text(text, window, cx);
    }

    /// `first`: the dialog opens, so with drafts it picks a stage that reads them.
    fn read_drafts(&mut self, first: bool, cx: &mut Context<Self>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            self.drafts = Some(0);
            return;
        };
        let answer = source.review_comments(&self.task_id);
        cx.spawn(async move |this, cx| {
            // A task whose comments cannot be read is sent back without them.
            let drafts = answer.await.map_or(0, |comments| draft_count(&comments));
            this.update(cx, |this, cx| {
                this.drafts = Some(drafts);
                if first && drafts > 0 && !this.readers.contains(&this.to) {
                    this.to = this.readers.last().unwrap_or(&this.to).clone();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The drafts that go to the picked stage.
    fn comments_to_send(&self) -> usize {
        let reads = self.readers.contains(&self.to);
        self.drafts.filter(|_| reads).unwrap_or(0)
    }

    fn name_of(&self, id: &str) -> String {
        self.options
            .iter()
            .find(|(each, _)| each == id)
            .map_or_else(|| id.to_owned(), |(_, name)| name.clone())
    }

    fn open_picker(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let options = self.options.clone();
        let picked = self.to.clone();
        let this = cx.weak_entity();
        let menu = ContextMenu::build(window, cx, move |menu, _, _| {
            options.into_iter().fold(menu, |menu, (id, name)| {
                let this = this.clone();
                let checked = id == picked;
                let entry = pick_entry(name, "undo-2", checked);
                menu.item(entry.handler(move |_, cx| {
                    let id = id.clone();
                    this.update(cx, |this, cx| {
                        this.to = id;
                        cx.notify();
                    })
                    .ok();
                }))
            })
        });
        MenuLayer::open(menu, event.position(), window, cx);
    }
}

impl EventEmitter<DismissEvent> for SendBackDialog {}

impl Focusable for SendBackDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl DialogView for SendBackDialog {
    fn tab_ring(&self, cx: &App) -> Vec<FocusHandle> {
        vec![
            self.pick_focus.clone(),
            self.reason.focus_handle(cx),
            self.cancel_focus.clone(),
            self.submit_focus.clone(),
        ]
    }

    fn busy(&self, _: &App) -> bool {
        self.busy
    }

    fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.drafts.is_none() {
            return;
        }
        self.busy = true;
        let (id, to) = (self.task_id.clone(), self.to.clone());
        let reason = send_back_reason(&self.reason.text(cx));
        let with_comments = self.comments_to_send() > 0;
        let written = self.dashboard.update(cx, |dashboard, cx| {
            if with_comments {
                return dashboard.send_back_with_comments(&id, to, reason, FAILED, cx);
            }
            let input = StageActionInput {
                action: StageAction::Reopen,
                stage: None,
                to: Some(to),
                reason,
            };
            dashboard.stage_action(&id, input, FAILED, cx)
        });
        cx.spawn(async move |this, cx| {
            let sent = written.await.is_ok();
            this.update(cx, |this, cx| {
                this.busy = false;
                if sent {
                    cx.emit(DismissEvent);
                } else {
                    this.read_drafts(false, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

impl Render for SendBackDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let picker = Button::new("send-back-to", self.name_of(&self.to))
            .style(ButtonStyle::Outlined)
            .full_width()
            .end_icon(Icon::new(IconName::ChevronDown).size(IconSize::Small))
            .track_focus(&self.pick_focus)
            .disabled(self.options.is_empty())
            .on_click(cx.listener(|this, event, window, cx| this.open_picker(event, window, cx)));
        let reads = self.readers.contains(&self.to);
        let note = drafts_note(self.drafts.unwrap_or(0), reads);
        let frame = DialogFrame::new(
            "Send the task back",
            cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
        )
        .footer(cancel_button(
            "Cancel",
            &self.cancel_focus,
            cx.listener(|_, _, _, cx| cx.emit(DismissEvent)),
        ))
        .footer(
            busy(
                primary_button(
                    send_back_label(self.comments_to_send()),
                    &self.submit_focus,
                    self.busy || self.drafts.is_none(),
                    cx.listener(|this, _, window, cx| this.submit(window, cx)),
                ),
                self.busy,
            )
            .tooltip(Tooltip::text(
                "The stage runs again, and the agent gets your reason with its prompt.",
            )),
        )
        .child(field("Back to", picker))
        .child(field("What should change?", input_box(&self.reason, cx)))
        .children(note.map(|note| Label::new(note).size(LabelSize::Small).color(Color::Muted)));
        div()
            .key_context("Dialog")
            .track_focus(&self.focus)
            .child(frame)
    }
}

#[cfg(test)]
#[path = "send_back_dialog_tests.rs"]
mod tests;
