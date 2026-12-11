//! The terminal, Changes, diff and editor flows of the owner's scale (T-0438, A2 to A4), split from
//! `flow_bench_steps.rs` to keep that file small.

use std::collections::BTreeMap;

use gpui::{AsyncApp, WindowHandle};

use super::super::note;
use super::term;
use crate::app::window::Root;

/// The flows run after the rows of `all`.
pub(super) async fn owner_flows(
    handle: WindowHandle<Root>,
    extra: &mut BTreeMap<String, f64>,
    cx: &mut AsyncApp,
) {
    note(
        "terminal full-screen panes",
        term::tui_spinner(handle, extra, cx).await,
    );
    note("terminal wide pane", term::wide(handle, extra, cx).await);
    note("terminal scroll", term::scroll(handle, cx).await);
    note("terminal drag", term::drag(handle, cx).await);
    note("terminal find", term::find_stall(handle, extra, cx).await);
    note(
        "agents grid events",
        term::grid_events(handle, extra, cx).await,
    );
    note("terminal parse", term::parse_app(handle, extra, cx).await);
    note(
        "changes pick 20000",
        super::super::big::changes_pick_20000(handle, cx).await,
    );
    note(
        "changes caret",
        super::super::big::changes_caret(handle, extra, cx).await,
    );
    note(
        "changes update",
        super::super::big::changes_update(handle, extra, cx).await,
    );
    note(
        "diff open 100000",
        super::super::big::diff_open_100000(handle, extra, cx).await,
    );
    note(
        "diff scroll 100000",
        super::super::big::diff_scroll_100000(handle, cx).await,
    );
    note(
        "diff hover 100000",
        super::super::big::diff_hover_100000(handle, cx).await,
    );
    note(
        "diff update 100000",
        super::super::big::diff_update_100000(handle, extra, cx).await,
    );
    note(
        "go to file",
        super::super::big::go_to_file_key(handle, cx).await,
    );
    note(
        "file tree refresh",
        super::super::big::file_tree_refresh(handle, extra, cx).await,
    );
    note(
        "editor jump",
        super::super::big::editor_jump(handle, extra, cx).await,
    );
    note(
        "editor hover",
        super::super::big::editor_hover(handle, extra, cx).await,
    );
    note(
        "editor find",
        super::super::big::editor_find_type(handle, extra, cx).await,
    );
    note(
        "editor hold key",
        super::super::big::editor_hold_key(handle, cx).await,
    );
}
