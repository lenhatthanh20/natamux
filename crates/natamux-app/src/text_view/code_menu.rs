//! The edit items of a code view's right-click menu (editor tab, diff sides): Cut, Copy, Paste
//! and Select All on the text. The blame items of the row follow them (`git/blame_marks.rs`).

use gpui::{Action, Entity, FocusHandle};
use ui::{ContextMenu, prelude::*};

use super::text_input::actions as own;
use crate::app::shortcuts::{GoToDefinition, ShowUsages};
use crate::components::menu::icon_entry;
use crate::git::code_target::RowMenu;

/// What the edit items need of the text input.
pub(super) struct EditState {
    focus: FocusHandle,
    selected: bool,
    read_only: bool,
    /// The click is on a name of a view that can go to definitions (T-0434).
    go_to: bool,
}

impl EditState {
    pub(super) fn new(focus: FocusHandle, selected: bool, read_only: bool, go_to: bool) -> Self {
        Self {
            focus,
            selected,
            read_only,
            go_to,
        }
    }
}

/// The whole menu of a right press on `row`: the edit items, then the blame items when blame is
/// attached.
pub(super) fn row_menu(
    edits: EditState,
    blame: Option<RowMenu>,
    row: Option<u32>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    ContextMenu::build(window, cx, move |menu, window, cx| {
        let menu = if edits.go_to {
            go_to_definition_item(menu, &edits.focus)
        } else {
            menu
        };
        let menu = fill_edit_items(menu, &edits.focus, edits.selected, edits.read_only);
        match blame {
            Some(blame) => blame(row, menu, window, cx),
            None => menu,
        }
    })
}

/// One edit item of the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct EditItem {
    pub label: &'static str,
    pub enabled: bool,
}

/// Cut and Copy need a selection; Cut and Paste need a text that can change.
pub(super) fn edit_items(selected: bool, read_only: bool) -> [EditItem; 4] {
    [
        EditItem {
            label: "Cut",
            enabled: selected && !read_only,
        },
        EditItem {
            label: "Copy",
            enabled: selected,
        },
        EditItem {
            label: "Paste",
            enabled: !read_only,
        },
        EditItem {
            label: "Select All",
            enabled: true,
        },
    ]
}

fn edit_icon(label: &str) -> &'static str {
    match label {
        "Cut" => "scissors",
        "Copy" => "copy",
        "Paste" => "clipboard",
        _ => "list-checks",
    }
}

/// The labels of the rows on a name: Go to Declaration or Usages, then Show Usages (T-0443).
pub(super) fn name_items(go_to: bool) -> &'static [&'static str] {
    if go_to {
        &["Go to Declaration or Usages", "Show Usages"]
    } else {
        &[]
    }
}

/// The name rows first, then a separator. Each sends its action to the input at `focus`, as the
/// edit items do: the editor around the input handles it.
fn go_to_definition_item(menu: ContextMenu, focus: &FocusHandle) -> ContextMenu {
    let go = icon_entry(name_items(true)[0], "search").sends(Box::new(GoToDefinition));
    let usages = icon_entry(name_items(true)[1], "list-tree").sends(Box::new(ShowUsages));
    menu.context(focus.clone())
        .item(go)
        .item(usages)
        .separator()
}

fn action_of(label: &str) -> Box<dyn Action> {
    match label {
        "Cut" => Box::new(own::Cut),
        "Copy" => Box::new(own::Copy),
        "Paste" => Box::new(own::Paste),
        _ => Box::new(own::SelectAll),
    }
}

/// Adds the edit items. Each sends its action to the text input at `focus`, so the menu shows
/// the input's keys and the input does the work as for the keys.
fn fill_edit_items(
    menu: ContextMenu,
    focus: &FocusHandle,
    selected: bool,
    read_only: bool,
) -> ContextMenu {
    let mut menu = menu.context(focus.clone());
    for item in edit_items(selected, read_only) {
        if item.label == "Select All" {
            menu = menu.separator();
        }
        // `sends` focuses the menu's context, the editor, before the action.
        let entry = icon_entry(item.label, edit_icon(item.label))
            .sends(action_of(item.label))
            .disabled(!item.enabled);
        menu = menu.item(entry);
    }
    menu
}

#[cfg(test)]
#[path = "code_menu_tests.rs"]
mod tests;
