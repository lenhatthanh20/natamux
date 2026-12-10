//! T-0432's `--shot` states: Go to File with a typed query, Find and Replace in Files on the
//! reviewed task, and Find in Folder… in the row menu of the Files tree.

use std::time::Duration;

use gpui::{App, AsyncApp, Entity, MouseButton, WindowHandle, point, px};

use super::dashboard::Dashboard;
use super::layout_mode::{DETAILS_WIDTH, RAIL_WIDTH};
use super::options::Shot;
use super::shots::REVIEWED;
use super::shots_input::{click, press, send, wait};
use super::view_rules::DetailsView;
use super::window::Root;
use crate::files::file_picker::open_file_picker;
use crate::files::file_search::{SearchMode, open_file_search};

/// Open in the editor tab behind the dialogs.
const SOURCE: &str = "src/checkout.ts";
/// Typed into Go to File, one key at a time: `src/cart.ts` and `src/checkout.ts` match.
const QUERY: [&str; 4] = ["c", "a", "r", "t"];
/// In several files of the fake worktree (`fake_files.json`).
const TERM: &str = "MAX_FILE_BYTES";
const NO_MATCH: &str = "zzzz-no-match";
/// Replace All of the dialog: its confirm opens.
const REPLACE_ALL: &str = if cfg!(target_os = "macos") {
    "cmd-alt-enter"
} else {
    "ctrl-alt-enter"
};
/// The file is read and drawn within this; CI takes the picture 3 s after start.
const READ: Duration = Duration::from_millis(1200);
/// The dialog is drawn and its search, 300 ms after it opens, answered by the fake.
const SEARCHED: Duration = Duration::from_millis(700);
/// From the top of the window to a row of the Files tree: the first rows are folders.
const FOLDER_ROW_Y: f32 = 130.;

pub fn is_search_shot(shot: Shot) -> bool {
    matches!(
        shot,
        Shot::FilePickerMatch
            | Shot::FindInFiles
            | Shot::FindInFilesEmpty
            | Shot::FindInFilesNone
            | Shot::ReplaceInFiles
            | Shot::ReplaceInFilesConfirm
            | Shot::FindInFolderMenu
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
    wait(READ, cx).await;
    if shot == Shot::FindInFolderMenu {
        folder_menu(handle, cx);
        return;
    }
    let opened = handle.update(cx, |root, window, cx| {
        let dashboard = root.dashboard().clone();
        let (mode, term) = match shot {
            Shot::FilePickerMatch => {
                open_file_picker(&dashboard, REVIEWED, window, cx);
                return;
            }
            Shot::FindInFiles => (SearchMode::Find, Some(TERM)),
            Shot::FindInFilesEmpty => (SearchMode::Find, None),
            Shot::FindInFilesNone => (SearchMode::Find, Some(NO_MATCH)),
            _ => (SearchMode::Replace, Some(TERM)),
        };
        let term = term.map(str::to_owned);
        open_file_search(&dashboard, REVIEWED, mode, None, term, window, cx);
    });
    if opened.is_err() {
        return;
    }
    // The field takes the focus and the list is read before the keys go out.
    wait(SEARCHED, cx).await;
    match shot {
        Shot::FilePickerMatch => press(handle, &QUERY, cx),
        Shot::ReplaceInFilesConfirm => press(handle, &[REPLACE_ALL], cx),
        _ => {}
    }
}

fn enter(shot: Shot, dashboard: &Entity<Dashboard>, cx: &mut App) {
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open(REVIEWED, cx);
        if shot == Shot::FindInFolderMenu {
            dashboard.show_files(REVIEWED, cx);
            return;
        }
        dashboard.set_details_view(DetailsView::Details, cx);
        dashboard.set_details_open(true, cx);
        dashboard.open_file(REVIEWED, SOURCE, cx);
    });
}

/// A right click on a folder row of the Files tree, in the middle of the panel left of the rail.
fn folder_menu(handle: WindowHandle<Root>, cx: &mut AsyncApp) {
    let at = handle.update(cx, |_, window, _| {
        let width = window.viewport_size().width;
        point(
            width - px(RAIL_WIDTH + DETAILS_WIDTH / 2.),
            px(FOLDER_ROW_Y),
        )
    });
    match at {
        Ok(at) => send(handle, click(MouseButton::Right, at), cx),
        Err(error) => eprintln!("shot: the window is gone: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::fake_daemon::FakeDaemon;

    #[test]
    fn the_shots_search_text_the_fake_worktree_has() {
        let fake = FakeDaemon::default();
        let text = |path: &str| {
            let file = fake.read_workspace_file(REVIEWED, path).ok();
            file.and_then(|file| file.text).unwrap_or_default()
        };
        assert!(text("src/cart.ts").contains(TERM));
        assert!(!text(SOURCE).is_empty());
        assert!(!text(SOURCE).contains(NO_MATCH));
    }
}
