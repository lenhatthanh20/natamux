//! The two text boxes of the Changes tab: the commit box under the files (`ChangesPanel.tsx`:
//! Generate and Commit all) and the comment box under the diff (`AgentComment.tsx`: Add comment,
//! Send now, with the lines that Ask agent quoted).

use gpui::{ClickEvent, Focusable, KeyContext};
use natamux_proto::workspaces::changes::ChangeScope;
use ui::{Tooltip, prelude::*};

use super::ChangesView;
use super::scope::OLD_SIDE_OFF;
use crate::agents::agent_choices::{DEFAULT_AGENT, agent_label, base_in, custom_agents};
use crate::app::source::reason;
use crate::components::button_rows::{end_row, lead_row};
use crate::components::button_style::{action_button, busy, key_hint, quiet_button};
use crate::components::form::{input_box, text_editor};
use crate::components::toast_rules::ToastTone;
use crate::components::toasts::toast;
use crate::git::change_rules::Side;
use crate::git::comment_rules::{
    REMOVE_QUOTE_LABEL, SENT_TEXT, chip_text, comment_for_agent, comment_label, comment_spinners,
    placeholder, send_reason, sent_status,
};
use crate::git::commit_rules::{commit_reason, draft_result, draft_tip, swap_kept};
use crate::text_view::text_box::TextBox;
use crate::workspaces::workspace_rules::GitStep;

/// The key hint and "Committing…" fit in this width; below it Commit all takes its own line.
const COMMIT_MIN: f32 = 136.;

impl ChangesView {
    /// Another task shows: each task has its own commit box and comment box. An answer that
    /// comes late (a draft, a commit that clears the box) holds the box of its own task.
    pub(super) fn enter_task(&mut self, task_id: &str, cx: &App) {
        let typed = |text_box: &Option<TextBox>| {
            text_box
                .as_ref()
                .is_some_and(|text_box| !text_box.text(cx).is_empty())
        };
        let message = self.message.take();
        // The text of a comment that was being edited is not a new comment later.
        let comment = self
            .comment
            .take()
            .filter(|_| self.review.editing.is_none());
        let has_text = typed(&message) || typed(&comment);
        let left = self.task_id.replace(task_id.to_owned());
        let left = left.map(|id| (id, (message, comment), has_text));
        let data = &self.dashboard.read(cx).data;
        let alive = |id: &str| data.task(id).is_some();
        (self.message, self.comment) = swap_kept(&mut self.kept_boxes, left, task_id, alive);
        self.drafting = false;
    }

    fn message_box(&mut self, window: &mut Window, cx: &mut App) -> TextBox {
        self.message
            .get_or_insert_with(|| text_editor("Commit message", Some((3, 3)), window, cx))
            .clone()
    }

    pub(super) fn comment_box(&mut self, window: &mut Window, cx: &mut App) -> TextBox {
        self.comment
            .get_or_insert_with(|| {
                text_editor("What should change, and why", Some((1, 4)), window, cx)
            })
            .clone()
    }

    /// Commit… of the header, the banner and the files-not-committed dialog: once the files are
    /// read, the box takes the focus and drafts a message when it is empty.
    pub(super) fn take_commit_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.task_id.clone() else {
            return;
        };
        if self.dashboard.read(cx).commit_request.as_deref() != Some(id.as_str()) {
            return;
        }
        if self.is_whole_branch() {
            // The commit box is in Uncommitted: the request waits for its files.
            cx.defer_in(window, |view, _, cx| {
                view.set_scope(ChangeScope::Uncommitted, cx)
            });
            return;
        }
        let Some(list) = self.list.as_ref() else {
            return;
        };
        let has_files = !list.is_empty();
        cx.defer_in(window, move |view, window, cx| {
            if !view
                .dashboard
                .update(cx, |dashboard, _| dashboard.take_commit_request(&id))
            {
                return;
            }
            if !has_files {
                return;
            }
            let message = view.message_box(window, cx);
            window.focus(&message.focus_handle(cx), cx);
            if message.text(cx).trim().is_empty() {
                view.draft(window, cx);
            }
        });
    }

    /// Generate (Mod+Shift+G in the box): the task's agent drafts a message. It takes the box
    /// only if the user did not type meanwhile.
    pub(super) fn draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.task_id.clone().filter(|_| !self.drafting) else {
            return;
        };
        let message = self.message_box(window, cx);
        let before = message.text(cx);
        self.drafting = true;
        let answer = self
            .dashboard
            .update(cx, |dashboard, cx| dashboard.draft_commit_message(&id, cx));
        cx.spawn_in(window, async move |view, cx| {
            let drafted = answer.await;
            view.update_in(cx, |view, window, cx| {
                // The box is the one of the task that asked, also after a switch of task.
                let shown = view.task_id.as_deref() == Some(id.as_str());
                view.drafting &= !shown;
                if let Ok(draft) = drafted {
                    let now = message.text(cx);
                    let text = draft_result(&before, &now, &draft.message);
                    message.set_text(text, window, cx);
                    message.move_to_end(window, cx);
                    if shown {
                        window.focus(&message.focus_handle(cx), cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Commit all (Mod+Enter in the box): the box empties only when the commit worked.
    pub(super) fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let message = self.message_box(window, cx);
        let text = message.text(cx).trim().to_owned();
        let committing = self.pending == Some(GitStep::Commit);
        if commit_reason(&text, self.drafting, self.git_busy(), committing).is_some() {
            return;
        }
        let files = self.list.as_ref().map_or(0, Vec::len);
        let workspace = self.workspace.clone();
        // `run_git` updates this view back, so it starts after this update ends.
        cx.spawn_in(window, async move |_, cx| {
            let started = workspace.update(cx, |workspace, cx| {
                workspace.run_git(
                    GitStep::Commit,
                    move |dashboard, id, cx| dashboard.commit(id, text, files, cx),
                    cx,
                )
            });
            let Ok(Some(answer)) = started else {
                return;
            };
            if answer.await.is_ok() {
                cx.update(|window, cx| message.set_text("", window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// Send now (no key): the comment, with the quoted lines, goes into the agent's terminal. A
    /// failure keeps the text and the quote.
    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(id), Some(path)) = (self.task_id.clone(), self.shown_path(cx)) else {
            return;
        };
        let comment = self.comment_box(window, cx);
        let written = comment.text(cx);
        if self.sending || send_reason(&written).is_some() {
            return;
        }
        let line = self.diff.update(cx, |diff, cx| diff.cursor_line(cx));
        let text = comment_for_agent(&path, &written, line, self.quote.as_ref());
        self.sending = true;
        self.sending_now = true;
        self.sent = None;
        let answer = self
            .dashboard
            .update(cx, |dashboard, cx| dashboard.send_to_agent(&id, text, cx));
        cx.spawn_in(window, async move |view, cx| {
            let result = answer.await;
            view.update_in(cx, |view, window, cx| {
                view.sending = false;
                view.sending_now = false;
                let result = result.map(|_| ()).map_err(|error| reason(&error));
                // The box is the one of the task that asked, also after a switch of task.
                if result.is_ok() {
                    comment.set_text("", window, cx);
                }
                if let Some(sent) = sent_status(view.task_id.as_deref(), &id, result) {
                    if sent.is_ok() {
                        view.quote = None;
                    }
                    view.sent = Some(sent);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Mod+Shift+A: quote the picked lines (Ask agent), or just go to the box.
    pub(super) fn comment_on_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(quote) = self.diff.update(cx, |diff, cx| diff.selection(window, cx)) {
            // The daemon pins an old-side comment to the last commit, which does not show here.
            if self.is_whole_branch() && quote.side == Side::Old {
                return toast(OLD_SIDE_OFF, ToastTone::Info, cx);
            }
            self.quote = Some(quote);
            self.sent = None;
        }
        let comment = self.comment_box(window, cx);
        window.focus(&comment.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn render_commit_box(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.is_whole_branch() {
            return None;
        }
        let message = self.message_box(window, cx);
        let text = message.text(cx);
        let committing = self.pending == Some(GitStep::Commit);
        let reason = commit_reason(&text, self.drafting, self.git_busy(), committing);
        let agent = self
            .task_id
            .as_ref()
            .and_then(|id| self.dashboard.read(cx).data.task(id))
            .and_then(|task| task.agent.clone())
            .unwrap_or_else(|| DEFAULT_AGENT.to_owned());
        let custom = custom_agents();
        let tip = draft_tip(base_in(&agent, &custom), &agent_label(Some(agent.as_str())));
        let generate = quiet_button("commit-generate", "Generate").start_icon(
            Icon::new(IconName::Sparkle)
                .size(IconSize::Small)
                .color(Color::Muted),
        );
        let generate = busy(generate, self.drafting)
            .tooltip(Tooltip::text(format!("{tip} (Mod+Shift+G)")))
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| view.draft(window, cx)));
        let off = reason.is_some() || committing;
        let label = if committing {
            "Committing…"
        } else {
            "Commit all"
        };
        let commit = busy(action_button("commit-all", label), committing)
            .full_width()
            .key_binding(key_hint("mod-enter", off))
            .disabled(off)
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| view.commit(window, cx)));
        let commit = match reason {
            Some(reason) => commit.tooltip(Tooltip::text(reason)).into_any_element(),
            None => commit.into_any_element(),
        };
        let mut context = KeyContext::default();
        context.add("NatamuxCommitBox");
        let commit_box = v_flex()
            .key_context(context)
            .flex_none()
            .p_2()
            .gap_2()
            .border_t_1()
            .border_color(cx.theme().colors().border)
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" && event.keystroke.modifiers.secondary() {
                    view.commit(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(input_box(&message, cx))
            .child(lead_row(generate, commit, COMMIT_MIN));
        Some(commit_box.into_any_element())
    }

    /// The chip of the lines Ask agent quoted, with its remove button.
    fn quote_chip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.quote.as_ref().map(|quote| {
            h_flex()
                .gap_1()
                .px_1p5()
                .py_0p5()
                .rounded_sm()
                .border_1()
                .border_color(cx.theme().colors().border)
                .child(Label::new(chip_text(quote)).size(LabelSize::XSmall))
                .child(
                    IconButton::new("comment-quote-remove", IconName::Close)
                        .icon_size(IconSize::XSmall)
                        .tooltip(Tooltip::text(REMOVE_QUOTE_LABEL))
                        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                            view.quote = None;
                            cx.notify();
                        })),
                )
                .into_any_element()
        })
    }

    fn cancel_clicked(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.cancel_edit(window, cx);
    }

    /// Why nothing was sent or added. A line of its own, where a long reason wraps: beside the
    /// label it was cut at the edge of the pane.
    fn comment_error(&self) -> Option<Div> {
        let error = self.sent.clone()?.err()?;
        let text = Label::new(error)
            .size(LabelSize::XSmall)
            .color(Color::Error);
        Some(div().debug_selector(|| "comment-error".into()).child(text))
    }

    pub(super) fn render_comment_box(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let comment = self.comment_box(window, cx);
        let shown_placeholder = placeholder(self.quote.as_ref());
        comment.set_placeholder(shown_placeholder, window, cx);
        let written = comment.text(cx);
        let line = self.diff.update(cx, |diff, cx| diff.cursor_line(cx));
        let label = match &self.review.editing {
            Some(id) => format!("Edit comment {id}"),
            None => comment_label(line, self.quote.as_ref()),
        };
        let sent = matches!(self.sent, Some(Ok(()))).then(|| {
            Label::new(SENT_TEXT)
                .size(LabelSize::XSmall)
                .color(Color::Success)
        });
        let chip = self.quote_chip(cx);
        let reason = send_reason(&written);
        let off = reason.is_some() || self.sending;
        let editing = self.review.editing.is_some();
        let add_label = if editing {
            "Save comment"
        } else {
            "Add comment"
        };
        let (adding, sending_now) = comment_spinners(self.sending, self.sending_now);
        let add = busy(action_button("comment-add", add_label), adding)
            .key_binding(key_hint("mod-enter", off))
            .disabled(off)
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| view.add_comment(window, cx)));
        let add = match reason {
            Some(reason) => add.tooltip(Tooltip::text(reason)).into_any_element(),
            None => add.into_any_element(),
        };
        // One-off send, no key: Cancel takes its place while a draft is edited.
        let second = if editing {
            quiet_button("comment-cancel", "Cancel").on_click(cx.listener(Self::cancel_clicked))
        } else {
            busy(quiet_button("comment-send", "Send now"), sending_now)
                .disabled(off)
                .on_click(cx.listener(|view, _: &ClickEvent, window, cx| view.send(window, cx)))
        };
        let mut context = KeyContext::default();
        context.add("NatamuxCommentBox");
        v_flex()
            .key_context(context)
            .flex_none()
            .px_3()
            .py_2()
            .gap_1p5()
            .border_t_1()
            .border_color(cx.theme().colors().border)
            .on_key_down(cx.listener(|view, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "enter" && event.keystroke.modifiers.secondary() {
                    view.add_comment(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                h_flex()
                    .gap_2()
                    .child(Label::new(label).size(LabelSize::Small).color(Color::Muted))
                    .children(sent),
            )
            .children(self.comment_error())
            .children(chip)
            .child(input_box(&comment, cx))
            .child(end_row([second.into_any_element(), add]))
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "changes_workspace_tests.rs"]
pub(super) mod workspace_tests;
