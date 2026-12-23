//! T-0422: how the Docs view shows a stage file that is not Markdown, on the fake daemon: the
//! header buttons each kind gets, and what the body draws. T-0426: the row and bar sizes,
//! Modified and Mod+S.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{AppContext as _, Entity, Focusable, TestAppContext, VisualTestContext};
use natamux_proto::workspaces::review_comments::{CommentSide, CommentState, ReviewComment};

use super::DocsTab;
use crate::app::dashboard::details::PanelRequest;
use crate::app::fake_daemon;
use crate::app::test_driver::{click_on, press, press_now, selection_of, type_text};
use crate::app::test_views;
use crate::git::code_target::FindTarget;
use crate::workspaces::docs_rules::Aim;

/// In review, with a workspace.
const WITH_WORKSPACE: &str = "T-0143";
/// Failed, with a workspace too.
const OTHER: &str = "T-0137";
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
    assert_eq!(row.size.height, gpui::px(24.));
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

/// Selects `range` in the Source view, with the focus in it, as a mouse drag does.
fn select(docs: &Entity<DocsTab>, range: std::ops::Range<usize>, cx: &mut VisualTestContext) {
    let view = docs.read_with(cx, |docs, _| docs.source.as_ref().unwrap().0.clone());
    cx.update(|window, cx| {
        view.select(range, window, cx);
        window.focus(&view.text_box().focus_handle(cx), cx);
    });
    cx.run_until_parked();
}

fn comments() -> Vec<ReviewComment> {
    fake_daemon::shared()
        .review_comments(WITH_WORKSPACE)
        .unwrap()
}

#[gpui::test]
fn the_comment_key_puts_a_draft_on_the_selected_lines(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "one\ntwo\nthree\n", cx);
    assert!(cx.debug_bounds("docs-comments").is_none());
    select(&docs, 5..10, cx);
    press(cx, "mod-shift-a");
    assert!(cx.debug_bounds("docs-comment-box").is_some(), "no box");
    // An empty box adds nothing.
    press(cx, "mod-enter");
    assert!(comments().is_empty());
    type_text(cx, "4 is wrong");
    press(cx, "mod-enter");

    let added = comments();
    assert_eq!(added.len(), 1, "{added:?}");
    assert_eq!(added[0].path, ".natamux-task/notes.txt");
    assert_eq!((added[0].start, added[0].end), (2, 3));
    assert_eq!(added[0].side, CommentSide::New);
    assert_eq!(added[0].body, "4 is wrong");
    assert_eq!(added[0].state, CommentState::Draft);
    assert!(cx.debug_bounds("docs-comment-box").is_none());
    assert!(cx.debug_bounds("docs-comment-c1").is_some(), "no row");
}

#[gpui::test]
fn the_rendered_view_and_a_file_being_edited_take_no_comment(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "plan2.md", "# Plan\n", cx);
    let can = |docs: &Entity<DocsTab>, cx: &mut VisualTestContext| {
        docs.update(cx, |docs, cx| docs.comment_button("plan2.md", cx).is_some())
    };
    assert!(!can(&docs, cx), "Rendered has no lines to pick");
    let dashboard = docs.read_with(cx, |docs, _| docs.dashboard.clone());
    dashboard.update(cx, |dashboard, cx| dashboard.set_docs_source(true, cx));
    cx.run_until_parked();
    assert!(can(&docs, cx));
    docs.update(cx, |docs, cx| docs.start_edit("plan2.md", cx));
    cx.run_until_parked();
    assert!(!can(&docs, cx));
}

#[gpui::test]
fn a_file_of_a_task_with_no_workspace_takes_no_comment(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(NO_WORKSPACE, "a.txt", "one\n", cx);
    let button = docs.update(cx, |docs, cx| docs.comment_button("a.txt", cx).is_some());
    assert!(!button);
}

#[gpui::test]
fn a_click_on_a_comment_shows_its_line_in_the_source(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "plan2.md", "# Plan\n\nGoal\n", cx);
    let path = ".natamux-task/plan2.md";
    fake_daemon::shared()
        .add_review_comment(
            WITH_WORKSPACE,
            path,
            CommentSide::New,
            (3, 3),
            "Why?".into(),
        )
        .unwrap();
    docs.update(cx, |docs, cx| docs.read_comments(cx));
    cx.run_until_parked();
    click_on(cx, "docs-comment-c1");
    cx.run_until_parked();
    let source = docs.read_with(cx, |docs, _| docs.source_editor()).unwrap();
    assert_eq!(selection_of(&source, cx), 8..8);
}

#[gpui::test]
fn a_click_on_a_comment_on_the_code_asks_changes_for_it(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "one\n", cx);
    fake_daemon::shared()
        .add_review_comment(
            WITH_WORKSPACE,
            "src/a.rs",
            CommentSide::New,
            (1, 1),
            "Why?".into(),
        )
        .unwrap();
    docs.update(cx, |docs, cx| docs.read_comments(cx));
    cx.run_until_parked();
    click_on(cx, "docs-comment-c1");
    cx.run_until_parked();
    let asked = docs.read_with(cx, |docs, cx| {
        docs.dashboard.read(cx).comment_request.clone()
    });
    assert_eq!(asked, Some((WITH_WORKSPACE.to_owned(), "c1".to_owned())));
}

/// An action starts at the focused view. After a tab switch that view can be gone, and the action
/// is lost; the button must work all the same.
#[gpui::test]
fn send_back_asks_the_panel_also_when_the_focused_view_is_gone(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "one\n", cx);
    let path = ".natamux-task/notes.txt";
    fake_daemon::shared()
        .add_review_comment(WITH_WORKSPACE, path, CommentSide::New, (1, 1), "No".into())
        .unwrap();
    docs.update(cx, |docs, cx| docs.read_comments(cx));
    let _gone = cx.update(|window, cx| {
        let gone = cx.focus_handle();
        window.focus(&gone, cx);
        gone
    });
    cx.run_until_parked();
    click_on(cx, "docs-send-back");
    cx.run_until_parked();
    let dashboard = docs.read_with(cx, |docs, _| docs.dashboard.clone());
    let request = dashboard.update(cx, |dashboard, _| {
        dashboard.take_panel_request(WITH_WORKSPACE)
    });
    assert_eq!(request, Some(PanelRequest::SendBack));
}

/// The tab goes away, as when another task shows, and a new one is made for `task`.
fn reopen<'a>(
    docs: Entity<DocsTab>,
    task: &str,
    cx: &'a mut VisualTestContext,
) -> (Entity<DocsTab>, &'a mut VisualTestContext) {
    let dashboard = docs.read_with(cx, |docs, _| docs.dashboard.clone());
    drop(docs);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    let task = task.to_owned();
    let (docs, cx) =
        cx.add_window_view(move |window, cx| DocsTab::new(dashboard, task, window, cx));
    cx.run_until_parked();
    (docs, cx)
}

/// What the comment box writes, and its text.
fn comment_box(docs: &Entity<DocsTab>, cx: &mut VisualTestContext) -> Option<(Aim, String)> {
    docs.read_with(cx, |docs, cx| {
        let (text_box, _) = docs.review.text_box.as_ref()?;
        Some((docs.aim(cx)?, text_box.text(cx)))
    })
}

#[gpui::test]
fn a_comment_not_added_yet_is_back_when_its_task_shows_again(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "one\ntwo\nthree\n", cx);
    select(&docs, 5..10, cx);
    press(cx, "mod-shift-a");
    type_text(cx, "4 is wrong");
    cx.run_until_parked();

    let (docs, cx) = reopen(docs, OTHER, cx);
    assert_eq!(comment_box(&docs, cx), None, "the box of another task");
    let (docs, cx) = reopen(docs, WITH_WORKSPACE, cx);
    assert!(cx.debug_bounds("docs-comment-box").is_some(), "no box");
    let aim = Aim::Lines {
        name: "notes.txt".to_owned(),
        start: 2,
        end: 3,
    };
    let kept = Some((aim, "4 is wrong".to_owned()));
    assert_eq!(comment_box(&docs, cx), kept);

    cx.update(|window, cx| docs.update(cx, |docs, cx| docs.save_comment(window, cx)));
    cx.run_until_parked();
    let added = comments();
    assert_eq!(added.len(), 1, "{added:?}");
    assert_eq!((added[0].start, added[0].end), (2, 3));
    let (docs, cx) = reopen(docs, WITH_WORKSPACE, cx);
    assert_eq!(comment_box(&docs, cx), None, "a saved comment is not kept");
}

#[gpui::test]
fn a_comment_saved_while_its_tab_went_away_is_not_offered_again(cx: &mut TestAppContext) {
    let (docs, cx) = docs_with(WITH_WORKSPACE, "notes.txt", "one\n", cx);
    select(&docs, 0..3, cx);
    press(cx, "mod-shift-a");
    type_text(cx, "4 is wrong");
    // The answer comes only after the tab is gone.
    press_now(cx, "mod-enter");
    let (docs, cx) = reopen(docs, WITH_WORKSPACE, cx);
    assert_eq!(comments().len(), 1);
    assert_eq!(comment_box(&docs, cx), None);
}

#[path = "docs_unsaved_tests.rs"]
mod unsaved;
