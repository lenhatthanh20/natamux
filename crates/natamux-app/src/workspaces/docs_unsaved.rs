//! The text in the comment box of the Docs tab that no comment holds yet: Edit does not replace
//! it, Send back waits while it changes a draft, and it stays when its draft is sent meanwhile.

use gpui::{ClickEvent, Focusable};
use natamux_proto::workspaces::review_comments::ReviewComment;
use ui::{Tooltip, prelude::*};

use super::docs_rules::Aim;
use super::docs_tab::DocsTab;
use crate::app::dashboard::details::PanelRequest;
use crate::components::button_style::action_button;
use crate::git::comment_rules::{UNSAVED_REASON, is_unsaved};
use crate::git::review_rules::{draft_count, send_back_label, stage_file_of};

const SEND_WAITS: &str = "Save or cancel the comment first";
const DRAFT_GONE: &str = "The comment was sent or deleted without this text";

fn body_in<'a>(comments: &'a [ReviewComment], id: &str) -> Option<&'a str> {
    let comment = comments.iter().find(|comment| comment.id == id)?;
    Some(&comment.body)
}

impl DocsTab {
    fn has_unsaved_comment(&self, cx: &App) -> bool {
        let Some(open) = self.store.read(cx).comment(&self.task_id) else {
            return false;
        };
        let saved = match &open.aim {
            Aim::Draft(id) => body_in(&self.review.comments, id),
            Aim::Lines { .. } => None,
        };
        is_unsaved(&open.text, saved)
    }

    /// The box changes a draft. The daemon would send the text the draft had before.
    fn changes_draft(&self, cx: &App) -> bool {
        let Some(open) = self.store.read(cx).comment(&self.task_id) else {
            return false;
        };
        let Aim::Draft(id) = &open.aim else {
            return false;
        };
        let saved = body_in(&self.review.comments, id);
        saved.is_some_and(|body| body.trim() != open.text.trim())
    }

    /// Edit of a draft: its text goes into the box, unless the box holds a text that would be lost.
    pub(super) fn edit_comment(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(body) = body_in(&self.review.comments, id).map(str::to_owned) else {
            return;
        };
        let unsaved = self.has_unsaved_comment(cx);
        self.review.error = unsaved.then(|| UNSAVED_REASON.to_owned());
        let text_box = self.comment_box(window, cx);
        if !unsaved {
            text_box.set_text(body.clone(), window, cx);
            self.keep_comment(Aim::Draft(id.to_owned()), body, cx);
        }
        window.focus(&text_box.focus_handle(cx), cx);
        cx.notify();
    }

    /// The draft `id` in the box was sent or deleted meanwhile; `comments` is the new list. A
    /// changed text stays: as a new comment on the same lines of a stage file. Lines of the code
    /// have no comment box here, so that text stays in the box to copy.
    pub(super) fn leave_draft(
        &mut self,
        id: &str,
        comments: &[ReviewComment],
        cx: &mut Context<Self>,
    ) {
        let text = match self.store.read(cx).comment(&self.task_id) {
            Some(open) => open.text.clone(),
            None => return,
        };
        let mut known = comments.iter().chain(&self.review.comments);
        let comment = known.find(|comment| comment.id == id).cloned();
        if !is_unsaved(&text, comment.as_ref().map(|c| c.body.as_str())) {
            self.drop_comment(cx);
            return;
        }
        self.review.error = Some(DRAFT_GONE.to_owned());
        let Some(comment) = comment else {
            return;
        };
        if let Some(name) = stage_file_of(&comment.path) {
            let (name, start, end) = (name.to_owned(), comment.start, comment.end);
            self.keep_comment(Aim::Lines { name, start, end }, text, cx);
        }
    }

    /// Send back with N comments opens the Send back dialog of the stage that waits. Not there
    /// with no draft, nor for a finished task, which has no stage to send back.
    pub(super) fn send_back_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drafts = draft_count(&self.review.comments);
        let dashboard = self.dashboard.read(cx);
        let task = dashboard.data.task(&self.task_id)?;
        if drafts == 0 || task.state.is_finished() {
            return None;
        }
        let waits = self.changes_draft(cx);
        let tip = if waits {
            SEND_WAITS
        } else {
            "Pick the stage to go back to"
        };
        let button = action_button("docs-send-back", send_back_label(drafts))
            .label_size(LabelSize::Small)
            .disabled(waits)
            .tooltip(Tooltip::text(tip))
            // Not the SendBackStage action: with the focus on a view that is not drawn any more, an
            // action starts above its handler and is lost.
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.dashboard.update(cx, |dashboard, cx| {
                    dashboard.request_panel(&this.task_id, PanelRequest::SendBack, cx)
                });
            }));
        let part = div()
            .debug_selector(|| "docs-send-back".into())
            .child(button);
        Some(part.into_any_element())
    }
}
