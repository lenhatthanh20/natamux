//! A pick of Rendered or Source moves the focus to the shown part, so the editor tab's keys
//! still work (T-0323, review rev 1). A CRLF file keeps its line ends (T-0343). The header shows
//! the folders as crumbs and the outline items around the caret (T-0425).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{AppContext as _, Entity, Focusable, TestAppContext, VisualTestContext};

use super::FileEditor;
use crate::app::dashboard::Dashboard;
use crate::app::fake_daemon;
use crate::app::source::Source;
use crate::app::test_views;
use crate::files::file_editor_header::header_crumbs;

const REVIEWED: &str = "T-0143";

#[path = "editor_tab_golden_tests.rs"]
mod golden;

/// `README.md` of the reviewed task of the fake, read and drawn, with the focus in its editor.
fn open_readme(cx: &mut TestAppContext) -> (Entity<FileEditor>, &mut VisualTestContext) {
    test_views::init(cx);
    cx.update(crate::app::shortcuts::bind);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (editor, cx) = cx.add_window_view(move |window, cx| {
        FileEditor::new(dashboard, "T-0143".into(), "README.md".into(), window, cx)
    });
    cx.run_until_parked();
    editor.update_in(cx, |editor, window, cx| {
        let body = editor.body.clone().expect("the body is drawn");
        window.focus(&body.read(cx).focus_handle(cx), cx);
    });
    cx.run_until_parked();
    (editor, cx)
}

fn mod_key(key: &str) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    format!("{modifier}-{key}")
}

#[gpui::test]
fn rendered_takes_the_focus_so_find_still_works(cx: &mut TestAppContext) {
    let (editor, cx) = open_readme(cx);
    editor.update_in(cx, |editor, window, cx| {
        editor.set_rendered(true, window, cx)
    });
    cx.run_until_parked();
    let focused = editor.update_in(cx, |editor, window, cx| {
        editor.focus_handle(cx).contains_focused(window, cx)
    });
    assert!(focused, "the focus is in the drawn editor tab");

    // Before the fix the focus stayed in the hidden editor and Mod+F did nothing.
    cx.simulate_keystrokes(&mod_key("f"));
    cx.run_until_parked();
    editor.read_with(cx, |editor, _| {
        assert!(!editor.rendered, "Find goes back to Source");
        assert!(editor.find.is_some(), "the find bar opened");
    });
}

#[gpui::test]
fn source_gives_the_focus_back_to_the_editor(cx: &mut TestAppContext) {
    let (editor, cx) = open_readme(cx);
    editor.update_in(cx, |editor, window, cx| {
        editor.set_rendered(true, window, cx)
    });
    cx.run_until_parked();
    let in_editor = editor.update_in(cx, |editor, window, cx| {
        editor.set_rendered(false, window, cx);
        let body = editor.body.clone().expect("the body is kept");
        body.read(cx).focus_handle(cx).is_focused(window)
    });
    assert!(in_editor);
}

#[gpui::test]
fn a_file_that_is_not_markdown_stays_on_source(cx: &mut TestAppContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (editor, cx) = cx.add_window_view(move |window, cx| {
        FileEditor::new(
            dashboard,
            "T-0143".into(),
            "src/checkout.ts".into(),
            window,
            cx,
        )
    });
    cx.run_until_parked();
    editor.update_in(cx, |editor, window, cx| {
        editor.set_rendered(true, window, cx)
    });
    editor.read_with(cx, |editor, _| assert!(!editor.rendered));
}

/// `path` with `text` in the reviewed task of the fake, read and drawn in an editor tab.
fn open_text<'a>(
    cx: &'a mut TestAppContext,
    path: &'static str,
    text: &str,
) -> (Entity<FileEditor>, &'a mut VisualTestContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    fake_daemon::shared().put_workspace_file(REVIEWED, path, text.to_owned());
    let (editor, cx) = cx.add_window_view(move |window, cx| {
        FileEditor::new(dashboard, REVIEWED.into(), path.into(), window, cx)
    });
    cx.run_until_parked();
    (editor, cx)
}

/// The editor's text becomes `text`, as typing would make it.
fn type_text(editor: &Entity<FileEditor>, text: &str, cx: &mut VisualTestContext) {
    let body = editor.read_with(cx, |editor, _| {
        editor.body.clone().expect("the body is drawn")
    });
    body.update(cx, |body, cx| body.view().replace_minimal(text, cx));
    cx.run_until_parked();
}

fn has_draft(editor: &Entity<FileEditor>, cx: &mut VisualTestContext) -> bool {
    editor.read_with(cx, |editor, cx| editor.draft(cx).is_some())
}

fn save(editor: &Entity<FileEditor>, cx: &mut VisualTestContext) {
    editor.update(cx, |editor, cx| editor.save(cx));
    cx.run_until_parked();
}

fn on_disk(path: &str) -> Option<String> {
    let file = fake_daemon::shared().read_workspace_file(REVIEWED, path);
    file.unwrap().text
}

#[gpui::test]
fn a_crlf_file_with_its_own_text_again_is_not_modified(cx: &mut TestAppContext) {
    let (editor, cx) = open_text(cx, "crlf.txt", "a\r\nb\r\n");
    assert!(!has_draft(&editor, cx), "a read makes no draft");
    type_text(&editor, "a\nB\n", cx);
    assert!(has_draft(&editor, cx));
    // Before the fix the LF text was compared with the CRLF text on disk, so it stayed a draft.
    type_text(&editor, "a\nb\n", cx);
    assert!(!has_draft(&editor, cx), "the text on disk again: no draft");
}

#[gpui::test]
fn a_crlf_file_is_kept_with_lf_breaks_once_read(cx: &mut TestAppContext) {
    let (editor, cx) = open_text(cx, "crlf.txt", "a\r\nb\r\n");
    let kept = editor.read_with(cx, |editor, _| {
        let disk = editor.disk.as_ref().expect("the file was read");
        (disk.text.clone(), editor.crlf)
    });
    // An edit compares with the disk text as it is, with no new LF copy each time.
    assert_eq!(kept, (Some("a\nb\n".to_owned()), true));
    type_text(&editor, "a\nB\n", cx);
    save(&editor, cx);
    let saved = editor.read_with(cx, |editor, _| {
        editor.disk.as_ref().and_then(|disk| disk.text.clone())
    });
    assert_eq!(saved.as_deref(), Some("a\nB\n"));
}

#[gpui::test]
fn a_crlf_file_is_saved_with_crlf(cx: &mut TestAppContext) {
    let (editor, cx) = open_text(cx, "crlf.txt", "a\r\nb\r\n");
    type_text(&editor, "a\nB\n", cx);
    save(&editor, cx);
    assert_eq!(on_disk("crlf.txt").as_deref(), Some("a\r\nB\r\n"));
    assert!(
        !has_draft(&editor, cx),
        "the saved text is the text on disk"
    );
}

#[gpui::test]
fn a_file_with_mixed_line_ends_is_saved_with_lf(cx: &mut TestAppContext) {
    let (editor, cx) = open_text(cx, "mixed.txt", "a\r\nb\nc\n");
    type_text(&editor, "a\nB\nc\n", cx);
    save(&editor, cx);
    assert_eq!(on_disk("mixed.txt").as_deref(), Some("a\nB\nc\n"));
}

#[gpui::test]
fn rendered_takes_the_text_again_only_after_an_edit(cx: &mut TestAppContext) {
    let (editor, cx) = open_text(cx, "notes.md", "# one\n");
    editor.update_in(cx, |editor, window, cx| {
        editor.set_rendered(true, window, cx)
    });
    cx.run_until_parked();
    let stale = |editor: &Entity<FileEditor>, cx: &mut VisualTestContext| {
        editor.read_with(cx, |editor, _| {
            editor.markdown.as_ref().unwrap().stale.get()
        })
    };
    assert!(!stale(&editor, cx), "a frame took the text");
    editor.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(!stale(&editor, cx), "a frame with the same text takes none");
    type_text(&editor, "# two\n", cx);
    assert!(!stale(&editor, cx), "the next frame took the new text");
}

#[test]
fn the_header_crumbs_are_the_folders() {
    assert!(header_crumbs(".gitattributes").is_empty());
    assert_eq!(header_crumbs("src/lib/a.ts"), vec!["src", "lib"]);
}

fn header_symbol(editor: &Entity<FileEditor>, cx: &mut VisualTestContext) -> Option<String> {
    editor.read_with(cx, |editor, _| editor.symbol.clone())
}

/// The caret to `line` and `column` (1-based), as Go to line moves it.
fn caret_to(editor: &Entity<FileEditor>, line: u32, column: u32, cx: &mut VisualTestContext) {
    editor.update_in(cx, |editor, window, cx| {
        let body = editor.body.clone().expect("the body is drawn");
        body.update(cx, |body, cx| body.go_to(line, Some(column), window, cx));
    });
    cx.run_until_parked();
}

#[gpui::test]
fn the_header_symbol_follows_the_caret(cx: &mut TestAppContext) {
    let text = "fn first() {\n    1;\n}\n\nfn second() {}\n";
    let (editor, cx) = open_text(cx, "src/header_symbol.rs", text);
    caret_to(&editor, 2, 5, cx);
    let symbol = header_symbol(&editor, cx);
    assert!(
        symbol
            .as_deref()
            .is_some_and(|symbol| symbol.contains("first")),
        "{symbol:?}"
    );
    caret_to(&editor, 4, 1, cx);
    assert_eq!(header_symbol(&editor, cx), None, "between the items");
    caret_to(&editor, 5, 4, cx);
    let symbol = header_symbol(&editor, cx);
    assert!(
        symbol
            .as_deref()
            .is_some_and(|symbol| symbol.contains("second")),
        "{symbol:?}"
    );
}

/// T-0469 B16: a read that started before a save and answers after it shows the old file.
#[gpui::test]
fn a_read_answer_after_a_save_changes_neither_text_nor_version(cx: &mut TestAppContext) {
    let (editor, cx) = open_text(cx, "late.txt", "one\n");
    let old = editor.read_with(cx, |editor, _| editor.disk.clone().expect("read"));
    let started = editor.read_with(cx, |editor, _| editor.reads);
    type_text(&editor, "two\n", cx);
    save(&editor, cx);
    let (version, reads) = editor.read_with(cx, |editor, _| {
        let disk = editor.disk.as_ref().expect("saved");
        (disk.version.clone(), editor.reads)
    });
    assert_ne!(version, old.version);
    assert!(reads > started, "the write bumps the counter");
    editor.update(cx, |editor, cx| editor.got(old, started, cx));
    cx.run_until_parked();
    let (text, disk) = editor.read_with(cx, |editor, cx| {
        let body = editor.body.as_ref().expect("body");
        (body.read(cx).text(cx), editor.disk.clone().expect("disk"))
    });
    assert_eq!(text, "two\n");
    assert_eq!(disk.version, version);
    assert_eq!(disk.text.as_deref(), Some("two\n"));
}
