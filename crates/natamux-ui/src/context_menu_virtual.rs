//! Long menus draw only the rows in view. A menu of 40 rows or fewer keeps the plain column.

use std::ops::Range;

use gpui::{AnyElement, Context, IntoElement, ListSizingBehavior, Styled, uniform_list};

use super::{ContextMenu, Row};

/// A menu with more rows than this uses the virtual list.
pub(super) const VIRTUAL_OVER: usize = 40;

/// Only entries and openers are all 30 px high; a line or a heading would break the list's
/// one-height rule, so a menu with one of them keeps the plain column.
pub(super) fn is_virtual(rows: &[Row]) -> bool {
    rows.len() > VIRTUAL_OVER
        && rows
            .iter()
            .all(|row| matches!(row, Row::Entry(_) | Row::Opener { .. }))
}

/// The row with the longest label: the list takes its width from it, as the plain column does.
pub(super) fn widest(rows: &[Row]) -> usize {
    let len = |row: &Row| match row {
        Row::Entry(entry) => entry.label.chars().count(),
        Row::Opener { label, .. } => label.chars().count(),
        _ => 0,
    };
    rows.iter()
        .enumerate()
        .max_by_key(|(_, row)| len(row))
        .map_or(0, |(ix, _)| ix)
}

impl ContextMenu {
    pub(super) fn virtual_rows(&self, cx: &mut Context<Self>) -> AnyElement {
        uniform_list(
            "context-menu-rows",
            self.rows.len(),
            cx.processor(|this, range: Range<usize>, window, cx| {
                range
                    .filter_map(|ix| Some(this.render_row(ix, this.rows.get(ix)?, window, cx)))
                    .collect::<Vec<AnyElement>>()
            }),
        )
        .track_scroll(&self.scroll)
        .min_h_0()
        .with_sizing_behavior(ListSizingBehavior::Infer)
        .with_width_from_item(Some(widest(&self.rows)))
        .into_any_element()
    }
}
