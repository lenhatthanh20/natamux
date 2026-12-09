//! T-0422: how the Docs view shows a stage file that is not Markdown, on the fake daemon: the
//! header buttons each kind gets, and what the body draws. T-0426: the row and bar sizes,
//! Modified and Mod+S.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

use super::DocsTab;
use crate::app::fake_daemon;
use crate::app::test_views;

/// In review, with a workspace.
const WITH_WORKSPACE: &str = "T-0143";
/// Ready, with no workspace.
const NO_WORKSPACE: &str = "T-0135";

/// The Docs view of `task` in a window, with `name` written as `text` and picked.
fn docs_with<'a>(
    task: &str,
    name: &str,
    text: &str,
    cx: &'a mut TestAppContext,
) -> (Entity<DocsTab>, &'a mut VisualTestContext) {
    fake_daemon::shared()
        .write_stage_file(task, name, text.to_owned())
        .unwrap();
    let task = task.to_owned();
    let (docs, _, cx) = test_views::init_app(cx, move |dashboard, window, cx| {
        cx.new(|cx| DocsTab::new(dashboard, task, window, cx))
    });
    docs.update(cx, |docs, cx| docs.pick(name.to_owned(), cx));
    cx.run_until_parked();
    (docs, cx)
}

#[gpui::test]
fn a_text_file_shows_its_source_with_no_switch_and_saves_an_edit(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "first", cx);
    let (controls, page) = docs.read_with(cx, |docs, cx| docs.controls("notes.txt", cx));
    assert!(!controls.switch, "a text file has no Rendered | Source");
    assert!(controls.edit);
    assert_eq!(page, None);
    assert!(cx.debug_bounds("docs-source").is_some(), "no source view");
    let shown = docs.read_with(cx, |docs, cx| {
        docs.source_editor().map(|editor| editor.text(cx))
    });
    assert_eq!(shown.as_deref(), Some("first"));

    docs.update(cx, |docs, cx| docs.start_edit("notes.txt", cx));
    cx.run_until_parked();
    docs.update(cx, |docs, cx| {
        docs.set_draft_text("notes.txt", "second".to_owned(), cx)
    });
    cx.update(|window, cx| docs.update(cx, |docs, cx| docs.save(window, cx)));
    cx.run_until_parked();

    let saved = fake_daemon::shared()
        .read_stage_file(WITH_WORKSPACE, "notes.txt")
        .unwrap();
    assert_eq!(saved.text, "second");
}

#[gpui::test]
fn an_image_draws_with_no_edit(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "shot.png", "", cx);
    let (controls, _) = docs.read_with(cx, |docs, cx| docs.controls("shot.png", cx));
    assert!(!controls.edit, "an image has no Edit");
    assert!(!controls.switch);
    let read = docs.read_with(cx, |docs, _| {
        docs.stage_image
            .as_ref()
            .map(|shown| (shown.key.0.clone(), matches!(shown.read, Some(Ok(_)))))
    });
    assert_eq!(read, Some(("shot.png".to_owned(), true)));
    assert!(
        cx.debug_bounds("docs-stage-image").is_some(),
        "the image was not drawn"
    );
    assert!(cx.debug_bounds("docs-source").is_none());
}

#[gpui::test]
fn a_page_opens_in_the_browser_only_while_the_task_has_a_workspace(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "report.html", "<p>r</p>", cx);
    let (controls, page) = docs.read_with(cx, |docs, cx| docs.controls("report.html", cx));
    assert!(controls.open_in_browser);
    assert!(controls.edit);
    assert!(!controls.switch);
    let page = page.expect("no path to open");
    assert!(page.ends_with(".natamux-task/report.html"), "{page:?}");
    assert!(cx.debug_bounds("docs-source").is_some(), "no source view");
}

#[gpui::test]
fn a_page_of_a_task_with_no_workspace_has_no_open_in_browser(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(NO_WORKSPACE, "report.html", "<p>r</p>", cx);
    let (controls, page) = docs.read_with(cx, |docs, cx| docs.controls("report.html", cx));
    assert!(!controls.open_in_browser);
    assert_eq!(page, None);
}

#[gpui::test]
fn a_binary_file_shows_the_not_text_line(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "dump.bin", "a\0b", cx);
    let (controls, _) = docs.read_with(cx, |docs, cx| docs.controls("dump.bin", cx));
    assert!(!controls.edit, "a binary file has no Edit");
    assert!(
        cx.debug_bounds("docs-not-text").is_some(),
        "the not-text line was not drawn"
    );
    assert!(cx.debug_bounds("docs-source").is_none());
}

fn mod_key(key: &str) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    format!("{modifier}-{key}")
}

/// T-0426: the list rows look like the Files tab, the bar like the editor header.
#[gpui::test]
fn rows_are_one_line_and_the_bar_is_as_high_as_the_editor_header(cx: &mut TestAppContext) {
    let (_, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "first", cx);
    // No details panel shows Docs here, so the list is the 208 px column of main.
    let list = cx.debug_bounds("docs-list").expect("no list column");
    assert_eq!(list.size.width, gpui::px(208.));
    let row = cx.debug_bounds("doc-notes.txt").expect("no row");
    assert_eq!(row.size.height, gpui::px(28.));
    let bar = cx.debug_bounds("docs-header").expect("no file bar");
    assert_eq!(bar.size.height, gpui::px(34.));
}

#[gpui::test]
fn modified_shows_only_once_the_text_changed(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "first", cx);
    docs.update(cx, |docs, cx| docs.start_edit("notes.txt", cx));
    cx.run_until_parked();
    assert!(
        cx.debug_bounds("docs-modified").is_none(),
        "nothing changed yet"
    );
    docs.update(cx, |docs, cx| {
        docs.set_draft_text("notes.txt", "second".to_owned(), cx)
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("docs-modified").is_some(), "no Modified");
}

#[gpui::test]
fn mod_s_saves_the_edit(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "keys.txt", "first", cx);
    docs.update(cx, |docs, cx| docs.start_edit("keys.txt", cx));
    cx.run_until_parked();
    docs.update(cx, |docs, cx| {
        docs.set_draft_text("keys.txt", "second".to_owned(), cx)
    });
    cx.run_until_parked();
    // The edit box has the focus, as after a click on Edit.
    cx.simulate_keystrokes(&mod_key("s"));
    cx.run_until_parked();
    let saved = fake_daemon::shared()
        .read_stage_file(WITH_WORKSPACE, "keys.txt")
        .unwrap();
    assert_eq!(saved.text, "second");
}
