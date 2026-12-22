//! One review comment as a row of a list, in the Changes panel and under the file in Docs.

use gpui::Stateful;
use natamux_proto::workspaces::review_comments::{CommentState, ReviewComment};
use ui::prelude::*;

use super::review_rules::{first_line, quote_preview, row_label};
use crate::components::text_size::row_text;

/// The id, lines and state, the first line of the body, and for an outdated comment the first
/// lines of what it was about. The caller adds the click.
pub fn comment_row(comment: &ReviewComment, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors();
    let sent = comment.state != CommentState::Draft;
    let quote = comment.outdated.then(|| {
        v_flex()
            .child(
                Label::new("outdated, the code changed")
                    .size(LabelSize::XSmall)
                    .color(Color::Warning),
            )
            .children(quote_preview(comment).into_iter().map(|line| {
                Label::new(line.to_owned())
                    .size(LabelSize::XSmall)
                    .color(Color::Muted)
                    .truncate()
            }))
    });
    v_flex()
        .id(SharedString::from(format!("review-row-{}", comment.id)))
        .px_2()
        .py_1()
        .rounded_sm()
        .cursor_pointer()
        .hover(|this| this.bg(colors.ghost_element_hover))
        .child(
            Label::new(row_label(comment))
                .size(LabelSize::XSmall)
                .color(if sent { Color::Muted } else { Color::Default }),
        )
        .child(
            Label::new(first_line(&comment.body).to_owned())
                .size(row_text())
                .truncate(),
        )
        .children(quote)
}
