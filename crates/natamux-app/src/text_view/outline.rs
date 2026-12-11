//! The outline of a text: the matcher lives in `natamux-syntax` (T-0434); this file keeps the
//! picker rows and the header's symbol, which only the app shows.

pub use natamux_syntax::outline::{
    OutlineItem, containing, outline, outline_in, symbol_path, warm,
};

use crate::files::outline_rules::OutlineRow;
use crate::git::languages::Lang;

/// `symbol_path` at byte `at`, from only the items that meet `at`: the editor header asks on each
/// key, and the whole outline of a 50,000-line file took about 200 ms.
pub fn symbol_at(
    lang: &'static Lang,
    tree: &tree_sitter::Tree,
    text: &str,
    at: usize,
) -> Option<String> {
    symbol_path(&outline_in(lang, tree, text, Some(at..at + 1)), at)
}

/// The picker rows of `items` (in text order) of `text`: 0-based row, and column in chars.
pub fn rows(items: &[OutlineItem], text: &str) -> Vec<OutlineRow> {
    let (mut at, mut row, mut line_start) = (0usize, 0u32, 0usize);
    items
        .iter()
        .map(|item| {
            let start = item.range.start;
            if start < at {
                // Out of order: count again from the top.
                (at, row, line_start) = (0, 0, 0);
            }
            let gap = text.get(at..start).unwrap_or_default();
            row += gap.matches('\n').count() as u32;
            if let Some(found) = gap.rfind('\n') {
                line_start = at + found + 1;
            }
            at = start;
            OutlineRow {
                text: item.text.clone(),
                depth: item.depth,
                row,
                column: text
                    .get(line_start..start)
                    .map_or(0, |part| part.chars().count()) as u32,
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "outline_tests.rs"]
mod tests;
