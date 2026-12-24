//! Key bindings and menus, built from the command registry (`app/commands.rs`). Zed's default
//! keymap names actions of crates the app does not have, so the app binds only what its screens
//! use: the registry's commands, the text box keys (`text_boxes.rs`) and the terminal keys below.

use gpui::{Action, App, KeyBinding, Menu, MenuItem, NoAction, actions};

use super::commands::{Command, is_single_key, reaches_app_from_terminal};
use super::commands::{MenuName, all_commands, command_by_id, keystroke, menu_items};
pub use super::commands_app::{
    AddProject, CheckForUpdates, ImportIssues, OpenJump, OpenPalette, OpenSettings, ResetZoom,
    RestartToUpdate, ShowShortcuts, ShowWhatsNew, ToggleAutomaticUpdates, UseCompactSize,
    UseDarkTheme, UseDefaultSize, UseLargeSize, UseLightTheme, UseSystemTheme, ZoomIn, ZoomOut,
};
pub use super::commands_editor::{
    FindInEditor, GoBack, GoForward, GoToDefinition, GoToLine, ReplaceAll, ReplaceInEditor,
    ShowOutline, ShowUsages, WorkspaceSymbols,
};
pub use super::commands_files::{
    CloseTab, FindInFiles, NextFileTab, OpenFileByName, PreviousFileTab, ReopenClosedFile,
    ReplaceInFiles, SaveFile, ShowDocsTab, ShowOpenFile, ShowWorktreeFiles,
};
pub use super::commands_stages::{MoveStageDown, MoveStageUp, ShowTasksProgress};
use crate::ime::ime_check::SubmitWord;

// Copy and Paste of the terminal, bound in its `Terminal` context.
actions!(natamux, [TerminalCopy, TerminalPaste]);

actions!(
    natamux,
    [
        Quit,
        Back,
        SubmitForm,
        ShowAllTasks,
        ShowTable,
        ShowBoard,
        ToggleSidebar,
        FocusFilter,
        NewWorkspace,
        NewTask,
        SelectNext,
        SelectPrevious,
        SelectFirst,
        SelectLast,
        OpenSelected,
        CollapseRow,
        ExpandRow,
        RenameRow,
        OpenRowMenu,
        RemoveRow,
        MarkReady,
        BlockTask,
        ResumeAgent,
        Approve,
        RequestChanges,
        UnblockTask,
        RetryTask,
        TogglePerfOverlay,
        SavePerfReport,
        StartBench,
        StopBench,
        CheckIme,
        CloseSettings,
        CloseTool,
        ShowAgents,
        ToggleAgents,
        MaximizePane,
        NewTerminal,
        FindInTerminal,
        FindNext,
        FindPrevious,
        ToggleDetails,
        ToggleSelectedDetails,
        EditTask,
        ShowProgress,
        ApproveStage,
        ReportStage,
        SkipStage,
        SendBackStage,
        ShowTerminalTab,
        ShowChangesTab,
        ShowHistoryTab,
        RefreshChanges,
        PrevFile,
        NextFile,
        ToggleViewed,
        NextChange,
        PrevChange,
        CommentOnDiff,
        OpenInEditor,
        RollbackFile,
        DraftCommit,
        AddReviewComment,
        SendReviewComments,
        CommitChanges,
        UndoMove
    ]
);

/// Each registry id with its action. `binds_every_command_to_an_action` checks none is missing.
macro_rules! command_actions {
    ($($id:literal => $action:expr,)*) => {
        /// The action of a registry command, for menus and buttons.
        pub fn action_for(id: &str) -> Option<Box<dyn Action>> {
            match id {
                $($id => Some(Box::new($action)),)*
                _ => None,
            }
        }

        fn command_bindings(mac: bool) -> Vec<KeyBinding> {
            let mut bindings = Vec::new();
            $(push_bindings($id, $action, mac, &mut bindings);)*
            bindings
        }
    };
}

command_actions! {
    "app.quit" => Quit,
    "escape" => Back,
    "form.submit" => SubmitForm,
    "view.tasks" => ShowAllTasks,
    "view.table" => ShowTable,
    "view.board" => ShowBoard,
    "sidebar.toggle" => ToggleSidebar,
    "filter.focus" => FocusFilter,
    "workspace.new" => NewWorkspace,
    "task.new" => NewTask,
    "list.next" => SelectNext,
    "list.previous" => SelectPrevious,
    "list.first" => SelectFirst,
    "list.last" => SelectLast,
    "task.open" => OpenSelected,
    "tree.collapse" => CollapseRow,
    "tree.expand" => ExpandRow,
    "row.rename" => RenameRow,
    "row.menu" => OpenRowMenu,
    "row.remove" => RemoveRow,
    "task.task.readied" => MarkReady,
    "task.task.blocked" => BlockTask,
    "task.agent.resumed" => ResumeAgent,
    "task.review.approved" => Approve,
    "task.review.changes-requested" => RequestChanges,
    "task.task.unblocked" => UnblockTask,
    "task.task.retried" => RetryTask,
    "tools.perf-overlay" => TogglePerfOverlay,
    "tools.save-perf" => SavePerfReport,
    "tools.bench" => StartBench,
    "tools.stop-bench" => StopBench,
    "tools.ime-check" => CheckIme,
    "tools.close" => CloseTool,
    "tools.ime-submit" => SubmitWord,
    "view.agents" => ShowAgents,
    "agents.toggle" => ToggleAgents,
    "pane.maximize" => MaximizePane,
    "shell.new" => NewTerminal,
    "terminal.find" => FindInTerminal,
    "find.next" => FindNext,
    "find.previous" => FindPrevious,
    "details.toggle" => ToggleDetails,
    "task.details" => ToggleSelectedDetails,
    "task.edit" => EditTask,
    "progress.show" => ShowProgress,
    "stage.approve" => ApproveStage,
    "stage.report" => ReportStage,
    "stage.skip" => SkipStage,
    "stage.send-back" => SendBackStage,
    "tab.terminal" => ShowTerminalTab,
    "tab.changes" => ShowChangesTab,
    "tab.history" => ShowHistoryTab,
    "changes.refresh" => RefreshChanges,
    "diff.prev-file" => PrevFile,
    "diff.next-file" => NextFile,
    "diff.viewed" => ToggleViewed,
    "diff.next-change" => NextChange,
    "diff.prev-change" => PrevChange,
    "diff.open-in-editor" => OpenInEditor,
    "diff.comment" => CommentOnDiff,
    "changes.rollback" => RollbackFile,
    "diff.undo-move" => UndoMove,
    "diff.draft-commit" => DraftCommit,
    "diff.add-comment" => AddReviewComment,
    "diff.send-comments" => SendReviewComments,
    "task.commit" => CommitChanges,
    "view.progress" => ShowTasksProgress,
    "stage.move-up" => MoveStageUp,
    "stage.move-down" => MoveStageDown,
    "tab.docs" => ShowDocsTab,
    "tab.editor" => ShowOpenFile,
    "files.show" => ShowWorktreeFiles,
    "file.save" => SaveFile,
    "tab.close" => CloseTab,
    "tab.next-file" => NextFileTab,
    "tab.previous-file" => PreviousFileTab,
    "file.reopen" => ReopenClosedFile,
    "files.open-by-name" => OpenFileByName,
    "files.find-in-files" => FindInFiles,
    "files.replace-in-files" => ReplaceInFiles,
    "editor.find" => FindInEditor,
    "editor.find-next" => FindNext,
    "editor.find-previous" => FindPrevious,
    "editor.replace" => ReplaceInEditor,
    "editor.replace-all" => ReplaceAll,
    "editor.go-to-line" => GoToLine,
    "editor.outline" => ShowOutline,
    "editor.go-to-definition" => GoToDefinition,
    "editor.show-usages" => ShowUsages,
    "editor.workspace-symbols" => WorkspaceSymbols,
    "editor.go-back" => GoBack,
    "editor.go-forward" => GoForward,
    "palette.open" => OpenPalette,
    "jump.open" => OpenJump,
    "help.shortcuts" => ShowShortcuts,
    "app.settings" => OpenSettings,
    "app.update-check" => CheckForUpdates,
    "app.update-auto" => ToggleAutomaticUpdates,
    "app.update-restart" => RestartToUpdate,
    "app.whats-new" => ShowWhatsNew,
    "theme.system" => UseSystemTheme,
    "theme.light" => UseLightTheme,
    "theme.dark" => UseDarkTheme,
    "ui-size.compact" => UseCompactSize,
    "ui-size.default" => UseDefaultSize,
    "ui-size.large" => UseLargeSize,
    "zoom.in" => ZoomIn,
    "zoom.out" => ZoomOut,
    "zoom.reset" => ResetZoom,
    "repo.add" => AddProject,
    "repo.import" => ImportIssues,
}

/// A command with an action. The others only name keys in the shortcut sheet, or are menu items
/// that the row and project menus run.
pub fn is_bound(command: &Command) -> bool {
    action_for(command.id).is_some()
}

fn push_bindings<A: Action + Clone>(id: &str, action: A, mac: bool, out: &mut Vec<KeyBinding>) {
    let Some(command) = command_by_id(id) else {
        return;
    };
    for key in command.keys_on(mac) {
        let stroke = keystroke(key, mac);
        if command.contexts.is_empty() {
            out.push(KeyBinding::new(&stroke, action.clone(), None));
        }
        for context in command.contexts {
            out.push(KeyBinding::new(&stroke, action.clone(), Some(context)));
        }
    }
}

/// Global chords the shell owns (Ctrl+B and the like off macOS) go to the terminal, not the app.
/// So does Esc: agents use it to stop (owner, 2026-10-22). The zoom keys reach the app, as in VS
/// Code (T-0355).
fn terminal_keeps(mac: bool) -> Vec<KeyBinding> {
    all_commands()
        .filter(|command| {
            command.contexts.is_empty() && is_bound(command) && !command.id.starts_with("zoom.")
        })
        .flat_map(|command| command.keys.iter())
        .filter(|key| {
            (!is_single_key(key) || **key == "Escape") && !reaches_app_from_terminal(key, mac)
        })
        .map(|key| KeyBinding::new(&keystroke(key, mac), NoAction, Some("Terminal")))
        .collect()
}

/// The Settings key (Mod+,) closes the popup while focus is in it (T-0306). The menu, the
/// palette and the account menu keep `OpenSettings`, which only opens. Each key context inside the
/// popup needs its own binding: `OpenSettings` has no context, so it wins over one that is not the
/// deepest.
fn settings_keys(mac: bool) -> Vec<KeyBinding> {
    command_by_id("app.settings")
        .map(|command| command.keys)
        .unwrap_or_default()
        .iter()
        .flat_map(|key| {
            let stroke = keystroke(key, mac);
            [SETTINGS_CONTEXT, SETTINGS_EDITOR, SETTINGS_STAGES]
                .map(|context| KeyBinding::new(&stroke, CloseSettings, Some(context)))
        })
        .collect()
}

/// Mod+Z in the diff's read-only editors undoes the last revert (T-0314). The text box keys bind
/// it to the editor's own undo at the same depth, and of two such bindings the later one wins,
/// so this goes after them.
fn diff_undo_keys(mac: bool) -> Vec<KeyBinding> {
    let mut bindings = Vec::new();
    push_bindings("diff.undo-move", UndoMove, mac, &mut bindings);
    bindings
}

/// The key context of the Settings popup's root.
pub const SETTINGS_CONTEXT: &str = "Settings";
/// The text boxes in the popup, such as its search.
const SETTINGS_EDITOR: &str = "Settings > Editor";
/// The stage list of a project's page (`commands_stages::STAGE_LIST`).
const SETTINGS_STAGES: &str = "Settings > StageList";

pub fn bind(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    let mac = cfg!(target_os = "macos");
    cx.bind_keys(command_bindings(mac));
    cx.bind_keys(settings_keys(mac));
    cx.bind_keys(terminal_keeps(mac));
    super::text_boxes::bind(cx, mac);
    cx.bind_keys(crate::components::docs_markdown::copy::bindings());
    cx.bind_keys(diff_undo_keys(mac));
    // A terminal sends ctrl-c and the like to the shell; only copy and paste are the app's.
    let (copy, paste) = if mac {
        ("cmd-c", "cmd-v")
    } else {
        ("ctrl-shift-c", "ctrl-shift-v")
    };
    cx.bind_keys([
        KeyBinding::new(copy, TerminalCopy, Some("Terminal")),
        KeyBinding::new(paste, TerminalPaste, Some("Terminal")),
    ]);
}

/// The menu bar: the registry's commands that have a menu, a separator between sections. The
/// menu shows each command's first key from the bindings. Only macOS draws it; elsewhere the
/// title bar's menu row (`menu_bar.rs`) reads the same items from `menu_of`.
pub fn set_menus(cx: &mut App) {
    cx.set_menus(MenuName::ALL.map(|name| Menu::new(name.title()).items(menu_of(name))));
}

/// Start step: off macOS the title bar's menu row reads the menus in the first frame.
pub fn set_menus_early(cx: &mut App) {
    if cfg!(not(target_os = "macos")) {
        crate::perf::report::timed("menus_ms", || set_menus(cx));
    }
}

/// Start step: the macOS menu bar is not drawn by the window, so it waits for the first frame.
pub fn set_menus_late(cx: &mut App) {
    if cfg!(target_os = "macos") {
        crate::perf::report::timed("menus_ms", || set_menus(cx));
    }
}

pub fn menu_of(name: MenuName) -> Vec<MenuItem> {
    menu_rows(name).into_iter().map(|(item, _)| item).collect()
}

/// The items of the menu `name`, each with the id of its command (none for a line).
pub fn menu_rows(name: MenuName) -> Vec<(MenuItem, Option<&'static str>)> {
    let mut items = Vec::new();
    let mut last_section = None;
    for (command, section) in menu_items(name) {
        let Some(action) = action_for(command.id) else {
            continue;
        };
        if last_section.is_some_and(|last| last != section) {
            items.push((MenuItem::separator(), None));
        }
        last_section = Some(section);
        let item = MenuItem::Action {
            name: menu_title(command).into(),
            action,
            os_action: None,
            checked: command.id == "app.update-auto" && super::update::automatic(),
            disabled: match command.id {
                "app.update-restart" => !super::update::ready(),
                "app.update-check" => super::update::busy(),
                _ => false,
            },
        };
        items.push((item, Some(command.id)));
    }
    items
}

/// A menu item's text where it differs from the command's title.
fn menu_title(command: &Command) -> String {
    match command.id {
        "app.settings" => "Settings\u{2026}".into(),
        "files.open-by-name" => "Open a File by Name\u{2026}".into(),
        "app.update-restart" => super::update::restart_title(),
        _ => command.title.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_commands_reach_the_app() {
        assert!(action_for("app.update-check").is_some());
        assert!(action_for("app.update-auto").is_some());
        assert!(action_for("app.update-restart").is_some());
        assert!(action_for("app.whats-new").is_some());
    }

    #[test]
    fn binds_every_command_with_a_key_or_a_menu_bar_item_to_an_action() {
        let reached = all_commands().filter(|command| {
            !command.documents_only && (!command.keys.is_empty() || command.menu.is_some())
        });
        for command in reached {
            assert!(action_for(command.id).is_some(), "{}", command.id);
        }
    }

    #[test]
    fn makes_one_binding_per_key_and_context() {
        for mac in [true, false] {
            let expected: usize = all_commands()
                .filter(|command| is_bound(command))
                .map(|command| command.keys_on(mac).count() * command.contexts.len().max(1))
                .sum();
            assert_eq!(command_bindings(mac).len(), expected, "mac {mac}");
        }
    }

    #[test]
    fn the_settings_key_closes_settings_only_inside_it() {
        for mac in [true, false] {
            let keys = settings_keys(mac);
            assert_eq!(keys.len(), 3);
            let strokes = |binding: &KeyBinding| -> Vec<String> {
                binding
                    .keystrokes()
                    .iter()
                    .map(ToString::to_string)
                    .collect()
            };
            let open = command_bindings(mac)
                .iter()
                .find(|binding| binding.action().name() == "natamux::OpenSettings")
                .map(strokes);
            for key in &keys {
                assert_eq!(key.action().name(), "natamux::CloseSettings");
                assert!(key.predicate().is_some());
                assert_eq!(open, Some(strokes(key)));
            }
        }
    }

    #[test]
    fn leaves_esc_and_the_shells_chords_to_the_terminal() {
        // On macOS only Esc: Cmd chords never reach a shell.
        assert_eq!(terminal_keeps(true).len(), 1);
        // Esc, and Mod+Q, Mod+B, Mod+[, Mod+Alt+B, Mod+K, Mod+,, Mod+J, Mod+W (a shell's delete
        // word), Mod+P (a shell's previous command) and the Mod+Alt tools: Ctrl chords without
        // Shift elsewhere. F1 reaches the app.
        assert_eq!(terminal_keeps(false).len(), 16);
    }

    #[test]
    fn the_zoom_keys_reach_the_app_from_a_terminal() {
        for mac in [true, false] {
            let zoom = ["=", "+", "-", "0"].map(|key| {
                let stroke = keystroke(&format!("Mod+{key}"), mac);
                KeyBinding::new(&stroke, NoAction, None).keystrokes()[0].to_string()
            });
            for binding in terminal_keeps(mac) {
                let stroke = binding.keystrokes()[0].to_string();
                assert!(!zoom.contains(&stroke), "{stroke}");
            }
            let bound: Vec<_> = command_bindings(mac)
                .iter()
                .filter(|binding| binding.action().name().contains("Zoom"))
                .map(|binding| binding.keystrokes()[0].to_string())
                .collect();
            assert_eq!(bound.len(), 4);
        }
    }
}
