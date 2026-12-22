//! Screen 6's commands: Docs, the open file and the files of the worktree (`view.ts` of the web),
//! Save in the editor, closing the open file, and Find and Replace in Files. Same registry as
//! `commands.rs`; `all_commands` joins the lists. The actions are declared here; `shortcuts.rs`
//! maps the ids to them.

use gpui::actions;

use super::commands::{
    BODY, CHANGES, Category, Command, MenuName, SheetGroup, When, command, group, hidden, keys,
    menu, when,
};
use crate::app::links::REVEAL_LABEL;
use crate::files::file_search::FILE_SEARCH;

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
        OpenFileByName,
        FindInFiles,
        ReplaceInFiles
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
    // No key: the row menu of a task runs it.
    command("row.reveal", REVEAL_LABEL, Category::Task),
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
    menu(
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
        MenuName::View,
        3,
    ),
    // T-0432. A focused terminal off macOS keeps Ctrl+Shift+F for its own find (`commands.rs`).
    menu(
        in_workspace(keys(
            group(
                command(
                    "files.find-in-files",
                    "Find in Files\u{2026}",
                    Category::Workspace,
                ),
                SheetGroup::Global,
            ),
            &["Mod+Shift+F"],
            &[],
        )),
        MenuName::View,
        3,
    ),
    menu(
        in_workspace(keys(
            group(
                command(
                    "files.replace-in-files",
                    "Replace in Files\u{2026}",
                    Category::Workspace,
                ),
                SheetGroup::Global,
            ),
            &["Mod+Shift+H"],
            &[],
        )),
        MenuName::View,
        3,
    ),
    // The keys of the Find in Files dialog: it handles them itself.
    search_key(
        "search.replace-row",
        "Replace the selected row (Find in Files)",
        &["Mod+Shift+1"],
    ),
    search_key(
        "search.replace-all",
        "Replace all (Find in Files)",
        &["Mod+Alt+Enter"],
    ),
    search_key(
        "search.dismiss",
        "Exclude or bring back a row (Find in Files)",
        &["Delete"],
    ),
    search_key(
        "search.history",
        "Show the earlier search terms (Find in Files)",
        &["Alt+ArrowDown"],
    ),
    search_key(
        "search.fold",
        "Fold or open a file of the results (Find in Files)",
        &["ArrowLeft", "ArrowRight"],
    ),
];

const IN_SEARCH: &[&str] = &[FILE_SEARCH];

/// A line of the shortcut sheet for a key of the Find in Files dialog, with no action.
const fn search_key(
    id: &'static str,
    title: &'static str,
    keys_of: &'static [&'static str],
) -> Command {
    Command {
        documents_only: true,
        ..hidden(group(
            keys(command(id, title, Category::Workspace), keys_of, IN_SEARCH),
            SheetGroup::Global,
        ))
    }
}

#[cfg(test)]
#[path = "commands_search_tests.rs"]
mod search_tests;
