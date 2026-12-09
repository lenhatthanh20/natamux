//! Screen 6's commands: Docs, the open file and the files of the worktree (`view.ts` of the web),
//! Save in the editor, and closing the open file. Same registry as `commands.rs`; `all_commands`
//! joins the lists. The actions are declared here; `shortcuts.rs` maps the ids to them.

use gpui::actions;

use super::commands::{
    BODY, CHANGES, Category, Command, MenuName, SheetGroup, When, command, group, hidden, keys,
    menu, when,
};

actions!(
    natamux,
    [
        ShowDocsTab,
        ShowOpenFile,
        ShowWorktreeFiles,
        SaveFile,
        CloseTab,
        NextFileTab,
        PreviousFileTab,
        ReopenClosedFile,
        OpenFileByName
    ]
);

/// The Docs tab, while none of its text boxes has the focus.
pub const DOCS: &str = "NatamuxDocs && not_editing";
/// The editor tab: Save works in its editor.
pub const FILE_EDITOR: &str = "NatamuxFileEditor";
/// Docs, also while its edit box has the focus: Save works there too (T-0426).
pub const DOCS_ANY: &str = "NatamuxDocs";

const fn in_workspace(command: Command) -> Command {
    when(command, When::InWorkspace)
}

/// No command takes 5: it showed the Docs tab before, and the open file has no key.
pub const FILE_COMMANDS: &[Command] = &[
    in_workspace(keys(
        group(
            command("tab.docs", "Show Docs", Category::View),
            SheetGroup::SingleKeys,
        ),
        &["4"],
        &[BODY, CHANGES, DOCS],
    )),
    menu(
        in_workspace(command("tab.editor", "Show the open file", Category::View)),
        MenuName::View,
        3,
    ),
    menu(
        in_workspace(command(
            "files.show",
            "Show the files of the worktree",
            Category::Workspace,
        )),
        MenuName::View,
        3,
    ),
    in_workspace(keys(
        hidden(command("file.save", "Save the file", Category::Task)),
        &["Mod+S"],
        &[FILE_EDITOR, DOCS_ANY],
    )),
    // Mod+W closes the active file's tab (T-0220).
    in_workspace(keys(
        group(
            command("tab.close", "Close the file", Category::View),
            SheetGroup::Global,
        ),
        &["Mod+W"],
        &[],
    )),
    // T-0402. Ctrl on every platform, as in other editors. In the editor tab only, so a shell
    // keeps Ctrl+Tab.
    in_workspace(keys(
        group(
            command("tab.next-file", "Next file tab", Category::View),
            SheetGroup::Global,
        ),
        &["Ctrl+Tab"],
        &[FILE_EDITOR],
    )),
    in_workspace(keys(
        group(
            command("tab.previous-file", "Previous file tab", Category::View),
            SheetGroup::Global,
        ),
        &["Ctrl+Shift+Tab"],
        &[FILE_EDITOR],
    )),
    in_workspace(keys(
        group(
            command("file.reopen", "Reopen the closed file", Category::View),
            SheetGroup::Global,
        ),
        &["Mod+Shift+T"],
        &[],
    )),
    in_workspace(keys(
        group(
            command(
                "files.open-by-name",
                "Open a file by name",
                Category::Workspace,
            ),
            SheetGroup::Global,
        ),
        &["Mod+P"],
        &[],
    )),
];
