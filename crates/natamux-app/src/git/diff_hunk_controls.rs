//! The buttons at the right of the change the cursor is in or the pointer is over (T-0314,
//! T-0316), on the working tree's side: Comment (the comment box, quoting the change's lines),
//! and inline also the revert icon. Side by side, revert is the `>>` in the middle gutter
//! (`diff_middle.rs`, T-0448), and the last commit's side has no buttons.

use gpui::{Pixels, WeakEntity};
use ui::{Tooltip, prelude::*};

use super::change_rules::Side;
use super::diff_arrows::Arrow;
use super::diff_model::Status;
use super::diff_view::{DiffView, LEFT};
use crate::app::shortcuts::CommentOnDiff;
use crate::text_view::diff_side::{DiffSide, Place};

pub const REVERT_TIP: &str = "Revert this change";
pub const COMMENT_TIP: &str = "Comment on this change";

/// The top of the rows a change's buttons may use: under the `pinned` header, if any.
pub(super) fn top_edge(place: &Place, pinned: bool) -> Pixels {
    if pinned {
        super::diff_header::header_bottom(place)
    } else {
        px(0.)
    }
}

/// The y of the buttons of a change shown in lines `first` to `last`: its first row, or the top
/// row while that row is scrolled above `top_edge`. None when no row of it shows.
pub(super) fn buttons_y(
    place: &Place,
    (first, last): (usize, usize),
    top_edge: Pixels,
) -> Option<Pixels> {
    let line_height = place.line_height();
    let (top, _) = place.line(first)?;
    let (last_top, last_rows) = place.line(last)?;
    let bottom = last_top + line_height * last_rows as f32;
    if bottom <= px(0.) || top >= place.size.height {
        return None;
    }
    Some(if top >= top_edge {
        top
    } else {
        top_edge.min(bottom - line_height)
    })
}

/// The buttons of the change `arrow` stands for, one row high: Comment, and the revert icon
/// when `revert` (inline). `row` keeps the ids apart.
fn hunk_buttons(
    view: WeakEntity<DiffView>,
    revert: bool,
    arrow: Arrow,
    row: usize,
    line_height: Pixels,
    cx: &App,
) -> AnyElement {
    let weak = view.clone();
    let revert = revert.then(|| {
        let button = IconButton::new(("diff-revert", row), IconName::Undo)
            .icon_size(IconSize::Small)
            .icon_color(Color::Muted)
            .disabled(arrow.moving)
            .tooltip(Tooltip::text(REVERT_TIP))
            .on_click(move |_, _, cx| {
                weak.update(cx, |view, cx| {
                    view.ask_revert(arrow.index, arrow.version, cx)
                })
                .ok();
            });
        div()
            .debug_selector(|| "DIFF-HUNK-REVERT".to_owned())
            .child(button)
    });
    let comment = IconButton::new(("diff-comment", row), IconName::Chat)
        .icon_size(IconSize::Small)
        .icon_color(Color::Muted)
        .tooltip(Tooltip::text(COMMENT_TIP))
        .on_click(move |_, window, cx| {
            view.update(cx, |view, cx| view.comment_hunk(arrow.index, window, cx))
                .ok();
        });
    h_flex()
        .h(line_height)
        .px_0p5()
        .gap_0p5()
        .rounded_sm()
        .border_1()
        .border_color(cx.theme().colors().border_variant)
        .bg(cx.theme().colors().editor_background)
        .block_mouse_except_scroll()
        .debug_selector(|| "DIFF-HUNK-BUTTONS-NEW".to_owned())
        .child(comment)
        .children(revert)
        .into_any_element()
}

impl DiffView {
    /// The buttons of the change the caret is in and of the one under the pointer (on the side
    /// or on its `>>`), at the right of its first row (or of the top row, while that row is
    /// scrolled above it or under the `pinned` header), as Zed's editor placed them: 10 px left
    /// of the scrollbar's room. None on the last commit's side of side by side.
    pub(super) fn hunk_buttons(
        &self,
        side: &DiffSide,
        index: usize,
        place: &Place,
        pinned: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let side_by_side = self
            .sides
            .as_ref()
            .is_some_and(|sides| sides.left.is_some());
        if side_by_side && index == LEFT {
            return Vec::new();
        }
        let top_edge = top_edge(place, pinned);
        let head = side.selection(cx).1;
        let caret = side
            .rows(cx, |rows| {
                let line = rows.lines.get(rows.line_at(head))?;
                line.hunk.filter(|_| line.status != Status::Unchanged)
            })
            .flatten();
        let mut active = vec![];
        let hovered = [self.hovered[index], self.gutter_hovered, caret];
        for hunk in hovered.into_iter().flatten() {
            if !active.contains(&hunk) {
                active.push(hunk);
            }
        }
        let line_height = place.line_height();
        let view = cx.weak_entity();
        let mut out = Vec::new();
        let near = place.lines_near_view();
        for hunk in active {
            let near = near.clone();
            let span = side
                .rows(cx, |rows| {
                    super::diff_view::spans::hunk_span(&rows.lines, hunk, near)
                })
                .flatten();
            let Some((first, last, old, row)) = span else {
                continue;
            };
            let Some(y) = buttons_y(place, (first, last), top_edge) else {
                continue;
            };
            let file_side = if old { Side::Old } else { Side::New };
            let Some(arrow) = self.arrow_at(file_side, row) else {
                continue;
            };
            let buttons = hunk_buttons(view.clone(), !side_by_side, arrow, first, line_height, cx);
            out.push(
                div()
                    .absolute()
                    .top(y)
                    .right(place.room + px(10.))
                    .child(buttons)
                    .into_any_element(),
            );
        }
        out
    }

    /// Comment: the change's working-tree lines are picked (the line after it for a deletion),
    /// and the Changes tab opens the comment box with them, as Mod+Shift+A does.
    pub fn comment_hunk(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(hunk), Some(diff)) = (self.hunks.get(index), &self.diff) else {
            return;
        };
        // The last line with text: a final line break leaves an empty row at the end.
        let breaks = diff.new.matches('\n').count() as u32;
        let last_line =
            (breaks + u32::from(!diff.new.ends_with('\n') && !diff.new.is_empty())).max(1);
        let first = (hunk.new.start + 1).min(last_line);
        let last = hunk.new.end.clamp(first, last_line);
        self.select_lines(first, last, window, cx);
        if let Some(sides) = &self.sides {
            sides.right.focus(window, cx);
        }
        window.dispatch_action(Box::new(CommentOnDiff), cx);
    }
}

#[cfg(test)]
#[path = "diff_hunk_tests.rs"]
mod tests;
