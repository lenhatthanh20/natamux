//! The items of the Files tree's row menu: Copy Path, Copy Relative Path and Reveal in Finder,
//! which the editor tabs and the Changes list add to their menus too, and Find in Folder…
//! (T-0432).

use gpui::{ClipboardItem, Entity, WeakEntity};
use ui::{ContextMenu, prelude::*};

use super::explorer_tree::copy_paths;
use super::file_search::{SearchMode, open_file_search};
use crate::app::dashboard::Dashboard;
use crate::app::links::{REVEAL_LABEL, reveal_in_file_manager, revealable};
use crate::components::menu::icon_entry;
use crate::components::toast_rules::ToastTone;

/// Copy Path (the full path; off while the task's folder is not known), Copy Relative Path and
/// Reveal in Finder (off when `revealable` says so, as for a deleted file) for the worktree path
/// `key` of a task; the root ("") has no relative path. The Changes list adds them to its row
/// menu too.
pub fn copy_path_items(
    menu: ContextMenu,
    dashboard: &Entity<Dashboard>,
    task_id: &str,
    key: &str,
    cx: &App,
) -> ContextMenu {
    let board = dashboard.read(cx);
    let workspace = board
        .data
        .task(task_id)
        .and_then(|task| task.workspace.clone());
    let (full, relative) = copy_paths(workspace.as_deref(), key);
    let daemon = board.source().and_then(|source| source.daemon_url());
    let shown = revealable(daemon, full.as_deref());
    let (to_full, to_relative) = (dashboard.downgrade(), dashboard.downgrade());
    let copy_full = icon_entry("Copy Path", "copy")
        .disabled(full.is_none())
        .handler(move |_, cx| {
            if let Some(path) = &full {
                copy_with_toast(&to_full, path, "path", cx);
            }
        });
    let copy_relative = icon_entry("Copy Relative Path", "copy")
        .disabled(relative.is_empty())
        .handler(move |_, cx| copy_with_toast(&to_relative, &relative, "relative path", cx));
    let reveal = icon_entry(REVEAL_LABEL, "external-link")
        .disabled(shown.is_none())
        .handler(move |_, cx| {
            if let Some(path) = &shown {
                reveal_in_file_manager(path, cx);
            }
        });
    menu.item(copy_full).item(copy_relative).item(reveal)
}

/// T-0432: Find in Folder… opens Find in Files on the folder `key`.
pub(super) fn find_in_folder_item(
    menu: ContextMenu,
    dashboard: &Entity<Dashboard>,
    task_id: &str,
    key: &str,
) -> ContextMenu {
    let (dashboard, task_id, folder) = (dashboard.clone(), task_id.to_owned(), key.to_owned());
    let find = icon_entry("Find in Folder\u{2026}", "search").handler(move |window, cx| {
        let (dashboard, task_id) = (dashboard.clone(), task_id.clone());
        let folder = Some(folder.clone());
        // After the menu closes, so its focus restore does not take the search field's.
        window.defer(cx, move |window, cx| {
            open_file_search(
                &dashboard,
                &task_id,
                SearchMode::Find,
                folder,
                None,
                window,
                cx,
            )
        });
    });
    menu.separator().item(find)
}

fn copy_with_toast(dashboard: &WeakEntity<Dashboard>, text: &str, what: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    let said = format!("Copied the {what}.");
    dashboard
        .update(cx, |dashboard, cx| {
            dashboard.toast(&said, ToastTone::Info, None, cx)
        })
        .ok();
}
