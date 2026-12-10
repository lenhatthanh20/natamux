//! T-0432: the Find and Replace in Files commands, and the keys bound on one platform only.

use crate::app::commands::{
    CommandState, MenuName, SheetGroup, TERMINAL, When, all_commands, command_by_id, keystroke,
};
use crate::app::commands_editor::FILE_VIEW;
use crate::app::shortcuts::{action_for, is_bound};
use crate::files::file_search::FILE_SEARCH;

#[test]
fn finds_and_replaces_in_files_from_the_view_menu_with_a_workspace_open() {
    let open = CommandState {
        workspace_open: true,
        ..CommandState::default()
    };
    for (id, key) in [
        ("files.find-in-files", "Mod+Shift+F"),
        ("files.replace-in-files", "Mod+Shift+H"),
    ] {
        let command = command_by_id(id);
        assert_eq!(command.map(|c| c.keys), Some(&[key][..]), "{id}");
        assert_eq!(command.map(|c| c.contexts.len()), Some(0), "{id}");
        assert_eq!(command.map(|c| c.when), Some(When::InWorkspace), "{id}");
        assert_eq!(command.map(|c| c.menu), Some(Some((MenuName::View, 3))));
        assert_eq!(command.map(|c| c.group), Some(Some(SheetGroup::Global)));
        assert_eq!(command.map(|c| c.hidden), Some(false), "{id}");
        let when = command.map(|c| c.when);
        assert_eq!(when.map(|w| w.holds(&open)), Some(true), "{id}");
        assert_eq!(
            when.map(|w| w.holds(&CommandState::default())),
            Some(false),
            "{id}"
        );
    }
    let name = |id: &str| action_for(id).map(|action| action.name());
    assert_eq!(name("files.find-in-files"), Some("natamux::FindInFiles"));
    assert_eq!(
        name("files.replace-in-files"),
        Some("natamux::ReplaceInFiles")
    );
    let by_name = command_by_id("files.open-by-name").map(|c| c.menu);
    assert_eq!(by_name, Some(Some((MenuName::View, 3))));
}

#[test]
fn keeps_mod_shift_f_for_the_terminal_find_off_macos_only() {
    let find = command_by_id("terminal.find");
    assert_eq!(find.map(|c| c.contexts), Some(&[TERMINAL][..]));
    let on = |mac: bool| find.map(|c| c.keys_on(mac).collect::<Vec<_>>());
    assert_eq!(on(true), Some(vec!["Mod+F"]));
    assert_eq!(on(false), Some(vec!["Mod+F", "Ctrl+Shift+F"]));
}

#[test]
fn replaces_in_the_editor_with_ctrl_h_off_macos_only() {
    let replace = command_by_id("editor.replace");
    assert_eq!(replace.map(|c| c.contexts), Some(&[FILE_VIEW][..]));
    let on = |mac: bool| replace.map(|c| c.keys_on(mac).collect::<Vec<_>>());
    assert_eq!(on(true), Some(vec!["Mod+Alt+F"]));
    assert_eq!(on(false), Some(vec!["Mod+Alt+F", "Ctrl+H"]));
    // Menus, tooltips and the sheet name the key of every platform.
    assert_eq!(replace.map(|c| c.keys), Some(&["Mod+Alt+F"][..]));
}

/// (context, gpui keystroke, id) of every bound key on one platform; "" is everywhere.
fn bindings(mac: bool) -> Vec<(&'static str, String, &'static str)> {
    let mut out = Vec::new();
    for command in all_commands().filter(|command| is_bound(command)) {
        for key in command.keys_on(mac) {
            let stroke = keystroke(key, mac);
            if command.contexts.is_empty() {
                out.push(("", stroke.clone(), command.id));
            }
            for context in command.contexts {
                out.push((*context, stroke.clone(), command.id));
            }
        }
    }
    out
}

/// `commands_tests.rs` checks `keys`; this checks the keys of one platform. The terminal's
/// Ctrl+Shift+F hides Find in Files there on purpose (spec T-0432, Decisions).
#[test]
fn a_key_of_one_platform_takes_no_other_key() {
    let all = bindings(false);
    let one_os = all_commands().filter(|command| !command.off_mac_keys.is_empty());
    for command in one_os {
        for key in command.off_mac_keys {
            let stroke = keystroke(key, false);
            let others: Vec<&str> = all
                .iter()
                .filter(|(context, other, id)| {
                    *other == stroke
                        && *id != command.id
                        && (context.is_empty() || command.contexts.contains(context))
                })
                .map(|(_, _, id)| *id)
                .collect();
            let allowed: &[&str] = match command.id {
                "terminal.find" => &["files.find-in-files"],
                _ => &[],
            };
            assert_eq!(others, allowed, "{} {stroke}", command.id);
        }
    }
}

#[test]
fn opens_find_in_files_from_a_terminal_on_macos() {
    let terminal: Vec<String> = bindings(true)
        .into_iter()
        .filter(|(context, _, _)| *context == TERMINAL)
        .map(|(_, stroke, _)| stroke)
        .collect();
    assert!(!terminal.contains(&"cmd-shift-f".to_owned()));
    assert!(terminal.contains(&"cmd-f".to_owned()));
    let global = bindings(true)
        .into_iter()
        .find(|(context, stroke, _)| context.is_empty() && stroke == "cmd-shift-f");
    assert_eq!(global.map(|(_, _, id)| id), Some("files.find-in-files"));
}

#[test]
fn names_the_keys_of_the_find_in_files_dialog_in_the_sheet() {
    for (id, key) in [
        ("search.replace-row", "Mod+Shift+1"),
        ("search.replace-all", "Mod+Alt+Enter"),
        ("search.dismiss", "Delete"),
        ("search.history", "Alt+ArrowDown"),
        ("search.fold", "ArrowLeft"),
    ] {
        let command = command_by_id(id);
        assert!(
            command.is_some_and(|c| c.documents_only && c.hidden && c.group.is_some()),
            "{id}"
        );
        assert_eq!(command.and_then(|c| c.keys.first().copied()), Some(key));
        assert_eq!(command.map(|c| c.contexts), Some(&[FILE_SEARCH][..]));
        assert!(action_for(id).is_none(), "{id}");
    }
}
