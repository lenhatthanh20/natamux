//! One text scale for the app (T-0158), so the sidebar, the lists, the tabs and the code agree:
//! 13 px for the main text of a row or a tab (code is 13 too, `theme::BASE_BUFFER_FONT_SIZE`),
//! Zed's Small (12) for meta text such as ids, ages and counts, 11 for the uppercase section heads.

use ui::prelude::*;

/// The size of `row_text`, in px at the base rem.
pub const ROW_TEXT: f32 = 13.0;

/// The main text of a row or a tab: sidebar, task table, file trees, changed files, history.
pub fn row_text() -> LabelSize {
    LabelSize::Custom(rems_from_px(ROW_TEXT))
}

/// The height of one row of a tree or a flat file list (Files, Changes, Docs), as PhpStorm's
/// 24 pt rows (T-0445). Pickers, popups and the sidebar keep their own heights.
pub const TREE_ROW_HEIGHT: f32 = 24.;
