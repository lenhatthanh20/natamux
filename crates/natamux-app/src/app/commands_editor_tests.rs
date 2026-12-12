//! T-0316: the editor keys and the find, go to line and symbol commands.

use super::super::commands::{EDITOR_COMMANDS, TERMINAL, all_commands, command_by_id, keystroke};

/// T-0316: an editor key never hides a key that works everywhere, and the stage list keeps
/// Alt+Up and Alt+Down to itself.
#[test]
fn editor_keys_do_not_take_a_global_key() {
    // Some keys are picked per platform at build time (editor.go-back), so a build checks the keys
    // of its own platform; CI tests on macOS and on Linux.
    {
        let mac = cfg!(target_os = "macos");
        let global: Vec<String> = all_commands()
            .filter(|command| command.contexts.is_empty())
            .flat_map(|command| command.keys.iter().map(move |key| keystroke(key, mac)))
            .collect();
        for command in EDITOR_COMMANDS {
            assert!(!command.contexts.is_empty(), "{}", command.id);
            for key in command.keys {
                let stroke = keystroke(key, mac);
                assert!(!global.contains(&stroke), "{} {stroke}", command.id);
                assert!(!stroke.starts_with("cmd-k") && !stroke.starts_with("ctrl-k"));
            }
        }
    }
    for id in ["stage.move-up", "stage.move-down"] {
        let contexts = command_by_id(id).map(|command| command.contexts);
        assert_eq!(
            contexts,
            Some(&[crate::app::commands_stages::STAGE_LIST][..]),
            "{id}"
        );
    }
}

#[test]
fn opens_find_go_to_line_and_symbols_in_the_diff_and_the_editor_tab() {
    use crate::app::commands_editor::{DIFF_VIEW, FILE_VIEW};
    for (id, key) in [
        ("editor.find", "Mod+F"),
        ("editor.go-to-line", "Ctrl+G"),
        ("editor.outline", "Mod+Shift+O"),
    ] {
        let command = command_by_id(id);
        assert_eq!(command.map(|c| c.keys), Some(&[key][..]), "{id}");
        assert_eq!(
            command.map(|c| c.contexts),
            Some(&[DIFF_VIEW, FILE_VIEW][..])
        );
        assert!(crate::app::shortcuts::action_for(id).is_some(), "{id}");
    }
    // The terminal keeps its own find.
    assert_eq!(
        command_by_id("terminal.find").map(|c| c.contexts),
        Some(&[TERMINAL][..])
    );
}

/// T-0434: Go to Definition, Go to symbol in workspace, Go Back and Go Forward, with VS Code's
/// keys.
#[test]
fn go_to_definition_workspace_symbols_and_history_have_keys_and_actions() {
    use crate::app::commands_editor::{DIFF_VIEW, FILE_VIEW};
    let (back, forward) = if cfg!(target_os = "macos") {
        ("Ctrl+-", "Ctrl+Shift+-")
    } else {
        ("Alt+ArrowLeft", "Alt+ArrowRight")
    };
    for (id, key) in [
        ("editor.go-to-definition", "F12"),
        ("editor.show-usages", "Shift+F12"),
        ("editor.workspace-symbols", "Mod+T"),
        ("editor.go-back", back),
        ("editor.go-forward", forward),
    ] {
        let command = command_by_id(id);
        assert_eq!(command.map(|c| c.keys), Some(&[key][..]), "{id}");
        let contexts: &[&str] = if matches!(id, "editor.go-to-definition" | "editor.show-usages") {
            &[DIFF_VIEW, FILE_VIEW]
        } else {
            &[FILE_VIEW]
        };
        assert_eq!(command.map(|c| c.contexts), Some(contexts), "{id}");
        assert!(crate::app::shortcuts::action_for(id).is_some(), "{id}");
    }
}

/// T-0443: the command reads as PhpStorm's action, and Show usages is a command of its own.
#[test]
fn the_definition_commands_have_their_titles() {
    let title = |id| command_by_id(id).map(|command| command.title);
    assert_eq!(
        title("editor.go-to-definition"),
        Some("Go to declaration or usages")
    );
    assert_eq!(title("editor.show-usages"), Some("Show usages"));
}

#[test]
fn the_history_keys_read_as_vs_code_writes_them() {
    assert_eq!(keystroke("Ctrl+-", true), "ctrl--");
    assert_eq!(keystroke("Ctrl+Shift+-", true), "ctrl-shift--");
    assert_eq!(keystroke("Alt+ArrowLeft", false), "alt-left");
}
