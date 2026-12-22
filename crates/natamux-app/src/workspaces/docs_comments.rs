//! Review comments in the Docs tab: Mod+Shift+A or Comment in the Source view opens a box on the
//! selected lines of the shown file, and the list under the file has the open comments with
//! Send back. The daemon keeps them with the comments of the Changes tab, and one send back
//! takes every draft.

use gpui::{ClickEvent, Focusable, KeyContext, Task};
use natamux_proto::stages::actions::STAGE_DIR;
use natamux_proto::workspaces::review_comments::{CommentSide, CommentState, ReviewComment};
use ui::{Tooltip, prelude::*};

use super::docs_rules::{DocKind, doc_kind, picked_lines};
use super::docs_tab::DocsTab;
use crate::app::commands::shortcut_of;
use crate::app::dashboard::Written;
use crate::app::shortcuts::SendBackStage;
use crate::app::source::reason;
use crate::app::view_rules::DetailsView;
use crate::components::button_rows::end_row;
use crate::components::button_style::{action_button, busy, key_hint, quiet_button};
use crate::components::chips::tip_with_keys;
use crate::components::form::{input_box, text_editor};
use crate::files::file_editor_body::line_offset;
use crate::files::file_editor_header::TOOL_SIZE;
use crate::git::change_rules::lines_label;
use crate::git::code_target::FindTarget;
use crate::git::comment_rules::{PLACEHOLDER, send_reason};
use crate::git::review_row::comment_row;
use crate::git::review_rules::{
    CommentAction, actions, docs_comments, draft_count, group_by_file, send_back_label,
    stage_file_of,
};
use crate::text_view::text_box::TextBox;

/// The rows scroll past this height, so the file above keeps room.
const LIST_MAX_HEIGHT: f32 = 200.;

/// What the comment box writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Aim {
    /// A new comment on these lines of a stage file; 0 and 0 is the whole file.
    Lines { name: String, start: u32, end: u32 },
    /// The text of the draft with this id.
    Draft(String),
}

impl Aim {
    fn label(&self) -> String {
        match self {
            Aim::Draft(id) => format!("Edit comment {id}"),
            Aim::Lines { name, start: 0, .. } => format!("Comment on {name} for the agent"),
            Aim::Lines { name, start, end } => {
                let lines = lines_label(*start, *end, "\u{2013}");
                format!("Comment on {name}, {lines} for the agent")
            }
        }
    }
}

/// The comments of the task and what the user is doing with them.
#[derive(Default)]
pub(super) struct DocsReview {
    pub(super) comments: Vec<ReviewComment>,
    /// The comment box shows while this is set.
    pub(super) aim: Option<Aim>,
    pub(super) text_box: Option<TextBox>,
    saving: bool,
    /// The last write that failed.
    error: Option<String>,
    /// A picked row waits until its file shows: the name and the line.
    jump: Option<(String, u32)>,
    _read: Option<Task<()>>,
}

impl DocsTab {
    /// The task's comments, pinned by the daemon. A failed read keeps what is shown.
    pub fn read_comments(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        let answer = source.review_comments(&self.task_id);
        self.review._read = Some(cx.spawn(async move |this, cx| {
            let Ok(comments) = answer.await else {
                return;
            };
            this.update(cx, |this, cx| this.apply_comments(comments, cx))
                .ok();
        }));
    }

    fn apply_comments(&mut self, comments: Vec<ReviewComment>, cx: &mut Context<Self>) {
        // A draft that was sent or deleted meanwhile takes no more edits.
        let is_draft = |id: &String| {
            let mut drafts = comments.iter().filter(|c| c.state == CommentState::Draft);
            drafts.any(|c| &c.id == id)
        };
        let gone = match &self.review.aim {
            Some(Aim::Draft(id)) => !is_draft(id),
            _ => false,
        };
        if gone {
            self.review.aim = None;
            self.review.text_box = None;
        }
        if gone || self.review.comments != comments {
            self.review.comments = comments;
            cx.notify();
        }
    }

    /// The Source view of a file of a workspace shows, so its lines can be picked.
    fn can_comment(&self, name: &str, cx: &App) -> bool {
        let dashboard = self.dashboard.read(cx);
        let task = dashboard.data.task(&self.task_id);
        let Some(text) = self.text_of(name).filter(|_| self.image.is_none()) else {
            return false;
        };
        let source = match doc_kind(name, Some(text)) {
            DocKind::Markdown => dashboard.view().docs_source,
            DocKind::Html | DocKind::Text => true,
            DocKind::Image | DocKind::Binary => false,
        };
        source
            && task.is_some_and(|task| task.workspace.is_some())
            && self.store.read(cx).doc(&self.task_id, name).is_none()
    }

    /// Comment, in the bar of a file whose lines can be picked.
    pub(super) fn comment_button(&self, name: &str, cx: &mut Context<Self>) -> Option<Button> {
        if !self.can_comment(name, cx) {
            return None;
        }
        let keys = shortcut_of("diff.comment").unwrap_or_default();
        let button = quiet_button("docs-comment", "Comment")
            .label_size(LabelSize::Small)
            .height(rems_from_px(TOOL_SIZE).into())
            .tooltip(tip_with_keys("Comment on the selected lines", keys))
            .on_click(cx.listener(|this, _, window, cx| this.comment_on_lines(window, cx)));
        Some(button)
    }

    /// The comment box has the focus: single keys are text there.
    pub(super) fn writes_comment(&self, window: &Window, cx: &App) -> bool {
        self.review
            .text_box
            .as_ref()
            .is_some_and(|text_box| text_box.is_focused(window, cx))
    }

    fn comment_box(&mut self, window: &mut Window, cx: &mut App) -> TextBox {
        self.review
            .text_box
            .get_or_insert_with(|| text_editor(PLACEHOLDER, Some((1, 4)), window, cx))
            .clone()
    }

    /// Mod+Shift+A and Comment: the box opens on the selected lines, or on the line of the caret.
    /// A draft that is being edited keeps its lines.
    pub(super) fn comment_on_lines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.current().filter(|name| self.can_comment(name, cx)) else {
            return;
        };
        let (start, end) = match &self.source {
            Some((view, shown)) if self.text_of(&name) == Some(shown.as_str()) => {
                view.read_selection(cx, picked_lines)
            }
            _ => return,
        };
        if !matches!(self.review.aim, Some(Aim::Draft(_))) {
            self.review.aim = Some(Aim::Lines { name, start, end });
        }
        self.review.error = None;
        let text_box = self.comment_box(window, cx);
        window.focus(&text_box.focus_handle(cx), cx);
        cx.notify();
    }

    /// Mod+Enter in the box. The box closes only when the daemon took the text.
    pub(super) fn save_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(aim), Some(text_box)) = (self.review.aim.clone(), &self.review.text_box) else {
            return;
        };
        let text = text_box.text(cx);
        if self.review.saving || send_reason(&text).is_some() {
            return;
        }
        self.review.saving = true;
        self.review.error = None;
        let id = self.task_id.clone();
        let answer = self.dashboard.update(cx, |dashboard, cx| match aim {
            Aim::Draft(draft) => dashboard.update_review_comment(&id, &draft, Some(text), None, cx),
            Aim::Lines { name, start, end } => {
                let path = format!("{STAGE_DIR}/{name}");
                let lines = (start, end);
                dashboard.add_review_comment(&id, &path, CommentSide::New, lines, text, cx)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = answer.await;
            this.update_in(cx, |this, window, cx| {
                this.review.saving = false;
                match result {
                    Ok(_) => {
                        this.close_comment(window, cx);
                        this.read_comments(cx);
                    }
                    Err(error) => this.review.error = Some(reason(&error)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The box goes away with its text, and the focus goes back to the file.
    fn close_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.writes_comment(window, cx) {
            let back = match &self.source {
                Some((view, _)) => view.text_box().focus_handle(cx),
                None => self.focus_handle(cx),
            };
            window.focus(&back, cx);
        }
        self.review.aim = None;
        self.review.text_box = None;
        self.review.error = None;
        cx.notify();
    }

    fn cancel_clicked(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.close_comment(window, cx);
    }

    fn edit_comment(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(comment) = self.review.comments.iter().find(|c| c.id == id) else {
            return;
        };
        let body = comment.body.clone();
        self.review.aim = Some(Aim::Draft(id.to_owned()));
        self.review.error = None;
        let text_box = self.comment_box(window, cx);
        text_box.set_text(body, window, cx);
        window.focus(&text_box.focus_handle(cx), cx);
        cx.notify();
    }

    fn run_comment_action(
        &mut self,
        action: CommentAction,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let task = self.task_id.clone();
        let state = match action {
            CommentAction::Edit => return self.edit_comment(id, window, cx),
            CommentAction::Delete => {
                let answer = self.dashboard.update(cx, |dashboard, cx| {
                    dashboard.delete_review_comment(&task, id, cx)
                });
                return self.finish_comment_write(answer, cx);
            }
            CommentAction::Resolve => CommentState::Resolved,
            CommentAction::Reopen => CommentState::Sent,
        };
        let answer = self.dashboard.update(cx, |dashboard, cx| {
            dashboard.update_review_comment(&task, id, None, Some(state), cx)
        });
        self.finish_comment_write(answer, cx);
    }

    /// After a write: read the list again, or show why it failed.
    fn finish_comment_write<T: 'static>(&mut self, answer: Written<T>, cx: &mut Context<Self>) {
        self.review.error = None;
        cx.spawn(async move |this, cx| {
            let result = answer.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(_) => this.read_comments(cx),
                    Err(error) => this.review.error = Some(reason(&error)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// A click on a row: its file shows as source with the caret on its line. A comment on the
    /// code shows in Changes.
    fn go_to_comment(&mut self, path: &str, line: u32, cx: &mut Context<Self>) {
        let Some(name) = stage_file_of(path).map(str::to_owned) else {
            self.dashboard.update(cx, |dashboard, cx| {
                dashboard.show_view(DetailsView::Changes, cx)
            });
            return;
        };
        self.pick(name.clone(), cx);
        self.review.jump = Some((name, line));
        self.dashboard
            .update(cx, |dashboard, cx| dashboard.set_docs_source(true, cx));
    }

    /// Runs a row's jump once the source of its file is drawn.
    pub(super) fn take_jump(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((wanted, line)) = self.review.jump.take() else {
            return;
        };
        let Some((view, text)) = self.source.as_ref().filter(|_| wanted == name) else {
            return;
        };
        let (view, at) = (view.clone(), line_offset(text, line, None));
        cx.defer_in(window, move |_, window, cx| {
            view.select(at..at, window, cx);
            window.focus(&view.text_box().focus_handle(cx), cx);
        });
    }

    /// The comment box and the list, under the shown file.
    pub(super) fn review_parts(&self, cx: &mut Context<Self>) -> AnyElement {
        let error = self.review.error.clone().map(|error| {
            div().flex_none().px_3().py_1().child(
                Label::new(error)
                    .size(LabelSize::XSmall)
                    .color(Color::Error),
            )
        });
        v_flex()
            .flex_none()
            .children(self.render_comment_box(cx))
            .children(error)
            .children(self.render_comment_list(cx))
            .into_any_element()
    }

    fn render_comment_box(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let aim = self.review.aim.as_ref()?;
        let text_box = self.review.text_box.clone()?;
        let add_label = match aim {
            Aim::Lines { .. } => "Add comment",
            Aim::Draft(_) => "Save comment",
        };
        let saving = self.review.saving;
        let off = saving || send_reason(&text_box.text(cx)).is_some();
        let add = busy(action_button("docs-comment-add", add_label), saving)
            .key_binding(key_hint("mod-enter", off))
            .disabled(off)
            .on_click(
                cx.listener(|this, _: &ClickEvent, window, cx| this.save_comment(window, cx)),
            );
        let cancel = quiet_button("docs-comment-cancel", "Cancel")
            .on_click(cx.listener(Self::cancel_clicked));
        let mut context = KeyContext::default();
        context.add("NatamuxCommentBox");
        let part = v_flex()
            .debug_selector(|| "docs-comment-box".into())
            .key_context(context)
            .flex_none()
            .px_3()
            .py_2()
            .gap_1p5()
            .border_t_1()
            .border_color(cx.theme().colors().border)
            .child(
                Label::new(aim.label())
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .child(input_box(&text_box, cx))
            .child(end_row([cancel.into_any_element(), add.into_any_element()]));
        Some(part.into_any_element())
    }

    fn render_comment_list(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let shown = docs_comments(&self.review.comments);
        if shown.is_empty() {
            return None;
        }
        let mut rows: Vec<AnyElement> = Vec::new();
        for group in group_by_file(&shown, false) {
            let file = stage_file_of(group.path).unwrap_or(group.path).to_owned();
            rows.push(
                div()
                    .px_2()
                    .pt_1()
                    .child(
                        Label::new(file)
                            .size(LabelSize::XSmall)
                            .color(Color::Muted)
                            .truncate(),
                    )
                    .into_any_element(),
            );
            for comment in group.comments {
                rows.push(self.render_row(comment, cx));
            }
        }
        let list = v_flex()
            .debug_selector(|| "docs-comments".into())
            .flex_none()
            .border_t_1()
            .border_color(cx.theme().colors().border)
            .child(
                h_flex()
                    .flex_none()
                    .px_3()
                    .py_1()
                    .gap_2()
                    .child(Label::new("Comments").size(LabelSize::Small))
                    .child(
                        Label::new(shown.len().to_string())
                            .size(LabelSize::Small)
                            .color(Color::Muted),
                    )
                    .child(div().flex_1())
                    .children(self.send_back_button(cx)),
            )
            .child(
                v_flex()
                    .id("docs-comment-list")
                    .max_h(px(LIST_MAX_HEIGHT))
                    .overflow_y_scroll()
                    .px_1()
                    .pb_1()
                    .children(rows),
            );
        Some(list.into_any_element())
    }

    fn render_row(&self, comment: &ReviewComment, cx: &mut Context<Self>) -> AnyElement {
        let mut buttons: Vec<AnyElement> = Vec::new();
        for action in actions(comment.state) {
            let (id, action) = (comment.id.clone(), *action);
            let button = quiet_button(
                SharedString::from(format!("docs-review-{id}-{}", action.label())),
                action.label(),
            )
            .size(ButtonSize::Compact)
            .label_size(LabelSize::XSmall)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.run_comment_action(action, &id, window, cx)
            }));
            buttons.push(button.into_any_element());
        }
        let (path, line) = (comment.path.clone(), comment.start);
        let selector = format!("docs-comment-{}", comment.id);
        comment_row(comment, cx)
            .debug_selector(move || selector)
            .child(h_flex().gap_1().children(buttons))
            .on_click(
                cx.listener(move |this, _: &ClickEvent, _, cx| this.go_to_comment(&path, line, cx)),
            )
            .into_any_element()
    }

    /// Send back with N comments opens the Send back dialog of the stage that waits. Not there
    /// with no draft, nor for a finished task, which has no stage to send back.
    fn send_back_button(&self, cx: &App) -> Option<AnyElement> {
        let drafts = draft_count(&self.review.comments);
        let dashboard = self.dashboard.read(cx);
        let task = dashboard.data.task(&self.task_id)?;
        if drafts == 0 || task.state.is_finished() {
            return None;
        }
        let button = action_button("docs-send-back", send_back_label(drafts))
            .label_size(LabelSize::Small)
            .tooltip(Tooltip::text("Pick the stage to go back to"))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(SendBackStage), cx));
        Some(button.into_any_element())
    }
}
