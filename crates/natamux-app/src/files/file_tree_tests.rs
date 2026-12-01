//! The Files tab builds only the rows in view (T-0396, C1). The count adds up over every draw,
//! so the limits are far under the 5,000 rows a full build costs for each draw.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, TestAppContext};
use natamux_proto::workspaces::files::{EntryKind, TreeEntry};

use super::FileTree;
use crate::app::test_views;
use ui::prelude::*;

/// A fixed-size box, as the details panel gives the tree.
struct Frame {
    tree: Entity<FileTree>,
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex().w(px(300.)).h(px(400.)).child(self.tree.clone())
    }
}

fn files(count: usize) -> Vec<TreeEntry> {
    (0..count)
        .map(|n| TreeEntry {
            name: format!("file-{n:05}.rs"),
            kind: EntryKind::File,
        })
        .collect()
}

#[gpui::test]
fn a_tree_of_thousands_of_rows_builds_only_the_rows_in_view_and_a_cursor_key_reveals_a_row(
    cx: &mut TestAppContext,
) {
    let (frame, _dashboard, cx) = test_views::init_app(cx, |dashboard, window, cx| {
        cx.new(|cx| {
            let tree = cx.new(|cx| FileTree::new(dashboard, "T-0001".to_owned(), window, cx));
            Frame { tree }
        })
    });
    cx.run_until_parked();
    let tree = frame.read_with(cx, |frame, _| frame.tree.clone());
    tree.update(cx, |tree, cx| {
        // The fake has no such task: the read of the root failed, and the error hides the rows.
        tree.reads.root_error = None;
        tree.reads.folders.insert(String::new(), files(5000));
        tree.reads.forget_rows();
        cx.notify();
    });
    cx.run_until_parked();
    let built = tree.read_with(cx, |tree, _| tree.built.get());
    assert!(built > 0 && built < 1000, "built {built} rows");

    cx.update(|window, cx| {
        let focus = tree.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    let top = tree.read_with(cx, |tree, _| tree.list.logical_scroll_top().item_ix);
    assert!(top > 4000, "the list stayed at item {top}");
    let built = tree.read_with(cx, |tree, _| tree.built.get());
    assert!(built < 1000, "built {built} rows");
}
