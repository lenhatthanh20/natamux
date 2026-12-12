//! Screen 6's `--shot` states: the Files tab, the Docs tab and the editor tab of the reviewed
//! task, and a drop target over a terminal. Drafts go into the draft store as an edit would put
//! them; the fake moves a file on disk for the conflict.

use std::time::Duration;

use gpui::{App, AsyncApp, Entity, Focusable as _, Window, WindowHandle};
use natamux_proto::workspaces::symbols::SymbolHit;

use super::dashboard::Dashboard;
use super::fake_daemon;
use super::options::Shot;
use super::shots_input::{TEXT_START, press};
use super::view_rules::DetailsView;
use super::window::Root;
use crate::files::draft_store::DraftStore;
use crate::files::file_drafts::FileDraft;
use crate::files::file_picker::open_file_picker;
use crate::files::file_reads::keep_open_folders;
use crate::files::file_tab_strip::open_tab_menu;
use crate::terminals::pane_drop::set_drop_target;
use crate::workspaces::docs_rules::DocDraft;

/// The reviewed task: its worktree, stage files and attachments are in `fake_files.json`.
const REVIEWED: &str = "T-0143";
/// The task of the terminals: Terminal 1 shows the drop outline.
const RUNNING: &str = "T-0146";
const DROP_TERMINAL: &str = "1";
const README: &str = "README.md";
const SOURCE: &str = "src/checkout.ts";
/// The term of the editor's find shot.
const FOUND_IN_SOURCE: &str = "coupon";
const SPEC: &str = "spec.md";
/// The stage files of the Docs shots of other types (T-0422).
const REPORT: &str = "report.html";
const REPORT_TEXT: &str = "<!doctype html>\n<html>\n  <head><title>Checkout report</title></head>\n  \
                           <body>\n    <h1>Checkout report</h1>\n    <p>All 12 checks pass.</p>\n  \
                           </body>\n</html>\n";
const SCREEN: &str = "screen.png";
const TABS: [&str; 11] = [
    README,
    ".gitignore",
    ".natamux.json",
    "package.json",
    ".claude/settings.json",
    ".codex/config.toml",
    ".github/workflows/ci.yml",
    // Shares its name with the root README.md, so its tab shows its folder.
    ".github/README.md",
    "src/cart.ts",
    SOURCE,
    "src/format.ts",
];
/// A line inside `checkout` of the source file.
const CARET_LINE: u32 = 4;
/// T-0434: the word of the Mod+hover and popup shots, and the text of the symbol picker's shot.
const LINKED: &str = "total";
/// T-0443: the line the hover hint shows over it.
const HINT: &str = "export const total = (items: Item[]) =>";
const SYMBOL_QUERY: &str = "mon";
/// The edits of the draft shots.
const SOURCE_EDIT: &str = "\n// Keep the total at zero or more, also with two coupons.\n";
const SPEC_EDIT: &str = "\n- A coupon equal to the cart total makes the total zero.\n";
/// The file is read and drawn within this.
const READ: Duration = Duration::from_millis(800);

pub fn is_files_shot(shot: Shot) -> bool {
    matches!(
        shot,
        Shot::DetailsFiles
            | Shot::WorkspaceDocs
            | Shot::WorkspaceDocsEdit
            | Shot::WorkspaceDocsEditSelection
            | Shot::WorkspaceDocsHtml
            | Shot::WorkspaceDocsImage
            | Shot::WorkspaceEditor
            | Shot::WorkspaceEditorSource
            | Shot::WorkspaceEditorDraft
            | Shot::WorkspaceEditorConflict
            | Shot::WorkspaceEditorTabs
            | Shot::WorkspaceEditorMarkdown
            | Shot::TerminalDropTarget
            | Shot::EditorFind
            | Shot::EditorReplace
            | Shot::EditorTabMenu
            | Shot::FilePicker
            | Shot::EditorGoToLine
            | Shot::EditorOutline
            | Shot::EditorUsages
            | Shot::EditorUsagesSearching
            | Shot::EditorChooseDeclaration
            | Shot::EditorHoverHint
            | Shot::EditorWorkspaceSymbols
            | Shot::EditorLinkHover
            | Shot::EditorBlame
            | Shot::EditorWhitespace
    )
}

pub async fn run(handle: WindowHandle<Root>, shot: Shot, cx: &mut AsyncApp) {
    let entered = handle.update(cx, |root, _, cx| {
        let dashboard = root.dashboard().clone();
        enter(shot, &dashboard, cx);
    });
    if entered.is_err() {
        return;
    }
    if matches!(
        shot,
        Shot::EditorFind
            | Shot::EditorReplace
            | Shot::EditorTabMenu
            | Shot::FilePicker
            | Shot::EditorGoToLine
            | Shot::EditorOutline
            | Shot::EditorUsages
            | Shot::EditorUsagesSearching
            | Shot::EditorChooseDeclaration
            | Shot::EditorHoverHint
            | Shot::EditorWorkspaceSymbols
            | Shot::EditorLinkHover
            | Shot::EditorBlame
            | Shot::WorkspaceEditorMarkdown
            | Shot::WorkspaceEditorSource
    ) {
        // The file is read and drawn; CI takes the picture 3 s after start.
        cx.background_executor().timer(READ + READ / 2).await;
        handle
            .update(cx, |root, window, cx| editor_tool(shot, root, window, cx))
            .ok();
        return;
    }
    if shot == Shot::WorkspaceDocsEditSelection {
        cx.background_executor().timer(READ).await;
        select_in_doc(handle, cx);
        return;
    }
    if shot != Shot::WorkspaceEditorConflict {
        return;
    }
    // The editor reads the draft's version first; then the agent writes the file.
    cx.background_executor().timer(READ).await;
    fake_daemon::shared().set_changed_on_disk(REVIEWED, SOURCE);
}

fn enter(shot: Shot, dashboard: &Entity<Dashboard>, cx: &mut App) {
    match shot {
        Shot::DetailsFiles => {
            keep_open_folders(REVIEWED, &["src".to_owned()].into(), cx);
            files_panel(dashboard, REVIEWED, cx);
        }
        Shot::WorkspaceDocs => {
            dashboard.update(cx, |dashboard, cx| {
                dashboard.open(REVIEWED, cx);
                dashboard.show_view(DetailsView::Docs, cx);
            });
        }
        Shot::WorkspaceDocsHtml | Shot::WorkspaceDocsImage => {
            let (name, text) = match shot {
                Shot::WorkspaceDocsHtml => (REPORT, REPORT_TEXT),
                _ => (SCREEN, ""),
            };
            fake_daemon::shared()
                .write_stage_file(REVIEWED, name, text.to_owned())
                .ok();
            dashboard.update(cx, |dashboard, cx| {
                dashboard.open_stage_file(REVIEWED, name, cx)
            });
        }
        Shot::WorkspaceDocsEdit | Shot::WorkspaceDocsEditSelection => {
            if shot == Shot::WorkspaceDocsEdit {
                doc_draft(REVIEWED, SPEC, cx);
            } else {
                doc_draft_after(REVIEWED, SPEC, "\t", cx);
            }
            panel(dashboard, REVIEWED, DetailsView::Progress, cx);
            dashboard.update(cx, |dashboard, cx| {
                dashboard.open_stage_file(REVIEWED, SPEC, cx)
            });
        }
        Shot::WorkspaceEditor | Shot::WorkspaceEditorMarkdown => {
            panel(dashboard, REVIEWED, DetailsView::Progress, cx);
            open_file(dashboard, README, cx);
        }
        Shot::WorkspaceEditorSource
        | Shot::EditorFind
        | Shot::EditorReplace
        | Shot::EditorTabMenu
        | Shot::FilePicker
        | Shot::EditorGoToLine
        | Shot::EditorOutline
        | Shot::EditorUsages
        | Shot::EditorUsagesSearching
        | Shot::EditorChooseDeclaration
        | Shot::EditorHoverHint
        | Shot::EditorWorkspaceSymbols
        | Shot::EditorLinkHover
        | Shot::EditorBlame
        | Shot::EditorWhitespace => {
            panel(dashboard, REVIEWED, DetailsView::Details, cx);
            open_file(dashboard, SOURCE, cx);
        }
        Shot::WorkspaceEditorDraft | Shot::WorkspaceEditorConflict => {
            file_draft(REVIEWED, SOURCE, cx);
            keep_open_folders(REVIEWED, &["src".to_owned()].into(), cx);
            files_panel(dashboard, REVIEWED, cx);
            open_file(dashboard, SOURCE, cx);
        }
        // T-0220: more tabs than one row holds, the active one with a draft.
        Shot::WorkspaceEditorTabs => {
            file_draft(REVIEWED, SOURCE, cx);
            panel(dashboard, REVIEWED, DetailsView::Progress, cx);
            for path in TABS {
                open_file(dashboard, path, cx);
            }
            open_file(dashboard, SOURCE, cx);
        }
        Shot::TerminalDropTarget => {
            set_drop_target(Some((RUNNING.to_owned(), DROP_TERMINAL.to_owned())), cx);
            files_panel(dashboard, RUNNING, cx);
        }
        _ => {}
    }
}

/// Focuses the Docs edit box and selects from after the tab and `#` down 7 rows and 5 chars on.
fn select_in_doc(handle: WindowHandle<Root>, cx: &mut AsyncApp) {
    let focused = handle.update(cx, |root, window, cx| {
        let docs = root.workspace_view().read(cx).docs().cloned();
        let edit = docs.and_then(|docs| docs.read(cx).edit_box());
        match edit {
            Some(edit) => window.focus(&edit.focus_handle(cx), cx),
            None => eprintln!("shot: the Docs edit box is not on screen"),
        }
    });
    if focused.is_err() {
        return;
    }
    press(handle, &[TEXT_START, "right", "right"], cx);
    press(handle, &["shift-down"; 7], cx);
    press(handle, &["shift-right"; 5], cx);
}

/// T-0316: the find bar, Go to line or Go to symbol over the source file's editor. T-0323:
/// README.md rendered. T-0425: the caret inside `checkout`, so the header shows its symbol.
fn editor_tool(shot: Shot, root: &mut Root, window: &mut Window, cx: &mut gpui::Context<Root>) {
    let path = if shot == Shot::WorkspaceEditorMarkdown {
        README
    } else {
        SOURCE
    };
    if shot == Shot::FilePicker {
        open_file_picker(root.dashboard(), REVIEWED, window, cx);
        return;
    }
    if shot == Shot::EditorTabMenu {
        // On the first tab at every shot size.
        let at = gpui::point(gpui::px(60.), gpui::px(60.));
        open_tab_menu(root.dashboard(), (REVIEWED, SOURCE), at, window, cx);
        return;
    }
    let editors = root.workspace_view().read(cx).file_editors().to_vec();
    let Some(editor) = editors.into_iter().find(|e| e.read(cx).path() == path) else {
        eprintln!("shot: {path} is not open");
        return;
    };
    editor.update(cx, |editor, cx| match shot {
        Shot::WorkspaceEditorMarkdown => editor.set_rendered(true, window, cx),
        Shot::EditorFind => editor.shot_find(FOUND_IN_SOURCE, window, cx),
        Shot::EditorReplace => editor.shot_replace(FOUND_IN_SOURCE, "voucher", window, cx),
        Shot::EditorGoToLine => editor.go_to_line(window, cx),
        Shot::EditorBlame => editor.annotate(cx),
        Shot::EditorUsages => editor.shot_usages(LINKED, window, cx),
        Shot::EditorUsagesSearching => editor.shot_usages_searching(LINKED, window, cx),
        Shot::EditorChooseDeclaration => {
            editor.shot_declarations(LINKED, definition_hits(), window, cx)
        }
        Shot::EditorHoverHint => editor.shot_hint(LINKED, HINT, cx),
        Shot::EditorWorkspaceSymbols => editor.shot_symbols(SYMBOL_QUERY, window, cx),
        Shot::EditorLinkHover => editor.shot_link(LINKED, cx),
        Shot::WorkspaceEditorSource => editor.go_to_when_ready(CARET_LINE, Some(3), cx),
        _ => editor.outline(window, cx),
    });
}

/// The rows of the Choose Declaration shot: two files define `total`, the same-folder one first.
fn definition_hits() -> Vec<SymbolHit> {
    let hit = |path: &str, row: u32, text: &str, container: Option<&str>| SymbolHit {
        path: path.to_owned(),
        row,
        column: 13,
        text: text.to_owned(),
        kind: "function".to_owned(),
        container: container.map(str::to_owned),
        exact: false,
        line: None,
    };
    vec![
        hit("src/cart.ts", 2, "export const total", None),
        hit(
            "src/legacy/cart.ts",
            11,
            "function total",
            Some("LegacyCart"),
        ),
    ]
}

/// The task's workspace with its panel open on `view`.
fn panel(dashboard: &Entity<Dashboard>, id: &str, view: DetailsView, cx: &mut App) {
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open(id, cx);
        dashboard.set_details_view(view, cx);
        dashboard.set_details_open(true, cx);
    });
}

fn files_panel(dashboard: &Entity<Dashboard>, id: &str, cx: &mut App) {
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open(id, cx);
        dashboard.show_files(id, cx);
    });
}

fn open_file(dashboard: &Entity<Dashboard>, path: &str, cx: &mut App) {
    dashboard.update(cx, |dashboard, cx| dashboard.open_file(REVIEWED, path, cx));
}

/// An edit of the file on the version the fake has now.
fn file_draft(task: &str, path: &str, cx: &mut App) {
    let Ok(file) = fake_daemon::shared().read_workspace_file(task, path) else {
        return;
    };
    let draft = FileDraft {
        text: format!("{}{SOURCE_EDIT}", file.text.unwrap_or_default()),
        version: file.version,
    };
    let store = DraftStore::global(cx);
    store.update(cx, |store, cx| store.set_file(task, path, Some(draft), cx));
}

/// An edit of the stage file that began on its time now, so no stale line shows.
pub(super) fn doc_draft(task: &str, name: &str, cx: &mut App) {
    doc_draft_after(task, name, "", cx);
}

/// `doc_draft`, with `before` put in front of the text.
fn doc_draft_after(task: &str, name: &str, before: &str, cx: &mut App) {
    let fake = fake_daemon::shared();
    let (Ok(file), Ok(list)) = (
        fake.read_stage_file(task, name),
        fake.list_stage_files(task),
    ) else {
        return;
    };
    let base = list
        .into_iter()
        .find(|entry| entry.name == name)
        .map(|entry| entry.modified_at);
    let draft = DocDraft {
        text: format!("{before}{}{SPEC_EDIT}", file.text),
        original: file.text,
        base,
    };
    let store = DraftStore::global(cx);
    store.update(cx, |store, cx| store.set_doc(task, name, Some(draft), cx));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shots_name_files_the_fake_has() {
        let fake = fake_daemon::FakeDaemon::default();
        assert!(fake.read_workspace_file(REVIEWED, README).is_ok());
        let source = fake.read_workspace_file(REVIEWED, SOURCE).unwrap();
        assert!(source.text.is_some());
        assert!(fake.read_stage_file(REVIEWED, SPEC).is_ok());
        assert!(
            fake.list_stage_files(REVIEWED)
                .unwrap()
                .iter()
                .any(|file| file.name == SPEC)
        );
        assert!(fake.list_folder(REVIEWED, "src").is_ok());
        assert!(fake.list_folder(RUNNING, "").is_ok());
    }
}
