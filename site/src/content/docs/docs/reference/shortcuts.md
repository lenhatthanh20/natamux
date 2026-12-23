---
title: Keyboard shortcuts
description: Every keyboard shortcut of the Natamux dashboard, grouped by area.
sidebar:
  order: 4
---

Press `?` in the dashboard, or pick **Keyboard shortcuts** in the account menu, to see this list inside the app. It has a **Search the shortcuts** field.

## Modifier keys

| In this page | macOS | Windows and Linux |
|---|---|---|
| `Mod` | ⌘ | Ctrl |
| `Alt` | ⌥ | Alt |
| `Shift` | ⇧ | Shift |
| `Ctrl` | Ctrl | Ctrl |

The dashboard shows shortcuts in tooltips and menus with the keys of your platform. ``Ctrl+Shift+` `` (below) is Ctrl on every platform.

## Where keys work

- **Single keys** such as `n` or `c` work only when the focus is on the page, not in a text field and not in a terminal. They would otherwise type a letter.
- **Chords** such as `Mod+K` work everywhere, except as the next point says.
- **In a terminal**, the shell owns the keys. On macOS the ⌘ chords still reach Natamux. On Windows and Linux only function keys and chords with `Ctrl+Shift` reach Natamux. `Ctrl+K`, `Ctrl+B` and `Ctrl+J` go to the shell. The zoom keys (`Ctrl+=`, `Ctrl+-`, `Ctrl+0`) are the exception: they zoom the app, as in VS Code.
- When a dialog, menu or the palette is open, it owns the keyboard.

## Global

| Action | Shortcut |
|---|---|
| Open the command palette | `Mod+K` or `F1` |
| Open the settings | `Mod+,` |
| Jump to a workspace | `Mod+J` |
| Open a file of the workspace by name | `Mod+P` |
| Find in Files | `Mod+Shift+F` |
| Replace in Files | `Mod+Shift+H` |
| Reopen the closed file | `Mod+Shift+T` |
| Next or previous file tab (focus in the editor tab) | `Ctrl+Tab`, `Ctrl+Shift+Tab` |
| Show or hide the sidebar | `Mod+B` |
| Show or hide the details | `Mod+Alt+B` |
| Submit the current form | `Mod+Enter` |
| Close the top layer, clear a field, or go back to All tasks | `Esc` |
| Zoom in | `Mod+=` or `Mod++` |
| Zoom out | `Mod+-` |
| Reset zoom | `Mod+0` |

`Mod+Enter` submits the form in a dialog, the commit box, the comment box and the task edit form. The primary button shows the shortcut.

`Esc` blurs a text field first. Then it closes the open workspace or the Agents view. Then it closes the details of the selected task.

## Single keys

| Action | Shortcut | Works when |
|---|---|---|
| Show the keyboard shortcuts | `?` | Anywhere outside a field |
| Search the sidebar | `/` | Anywhere outside a field |
| Start a task | `c` | Anywhere outside a field |
| Add a task | `n` | Anywhere outside a field |
| Select the next task | `j` or `↓` | The task list is shown |
| Select the previous task | `k` or `↑` | The task list is shown |
| Open the selected task | `Enter` | A task is selected and the focus is on the page |
| Show or hide the details of the selected task | `i` | A task is selected |
| Edit the selected task | `e` | A task is selected |
| Approve | `a` | The selected task is in review |
| Request changes | `r` | The selected task is in review |
| Show the Terminal tab | `1` | A workspace is open |
| Show the Changes tab | `2` | A workspace is open |
| Show the History tab | `3` | A workspace is open |
| Show the Docs tab | `4` | A workspace is open |
| Read the changes and the history again | `Shift+R` | A workspace is open |

`n` closes the open workspace and puts the cursor in the **Add a task to the backlog (n)** field.

## Text boxes

Text boxes take the keys of a text field in a web page. Add `Shift` to a move to select instead. `Page Up` and `Page Down` do not select.

| Action | macOS | Windows and Linux |
|---|---|---|
| Move by word | `Alt+←`, `Alt+→` | `Ctrl+←`, `Ctrl+→` |
| Move to the start or end of the line | `Home`, `End`, `Mod+←`, `Mod+→` | `Home`, `End` |
| Delete the word before or after | `Alt+Backspace`, `Alt+Delete` | `Ctrl+Backspace`, `Ctrl+Delete` |
| Delete to the start of the line | `Mod+Backspace` | — |
| Move up or down a line | `↑`, `↓` | `↑`, `↓` |
| Move up or down a page | `Page Up`, `Page Down` | `Page Up`, `Page Down` |
| Move to the start or end of the text | `Mod+↑`, `Mod+↓` | `Ctrl+Home`, `Ctrl+End` |
| Start a new line | `Enter` | `Enter` |

The last four rows work in boxes of many lines, such as **Notes**, the commit box and the comment box. In a box of one line, `↑` and `↓` go to the list around it, such as the palette results. Long lines wrap at the edge of the box. `Tab` moves to the next field.

## Lists and trees

These keys work in the sidebar tree, the task table and the changed files list.

| Action | Shortcut |
|---|---|
| Move up or down | `↑` `↓` (and `j` `k` in the task table) |
| First or last row | `Home` `End` |
| Collapse or expand a group | `←` `→` |
| Rename the workspace | `F2` |
| Open the menu of the row | `Shift+F10` or `Menu` |
| Remove the workspace (asks first) | `Delete` |

`F2`, `Delete` and the row menu are for workspace rows in the sidebar. In the task table, `Enter` opens a task and `i` shows its details.

## Project settings

These work in the **Stages** tab of the project settings, with the focus on a stage in the list.

| Action | Shortcut |
|---|---|
| Move the stage up | `Alt+ArrowUp` |
| Move the stage down | `Alt+ArrowDown` |
| Save the settings | `Mod+Enter` |

The row menu has the same moves as **Move up** and **Move down**. See [Project settings](/docs/guides/project-settings/).

## Panes and terminals

| Action | Shortcut |
|---|---|
| Maximize or restore the task's terminals | `Mod+Shift+Enter` |
| New terminal | ``Ctrl+Shift+` `` |
| Find in the terminal | `Cmd+F` on macOS, `Ctrl+Shift+F` on Windows and Linux |

`Cmd+Shift+F` on macOS opens Find in Files, also in a terminal. On Windows and Linux `Ctrl+Shift+F` finds in a focused terminal and opens Find in Files everywhere else. In the find bar, `Enter` goes to the next match, `Shift+Enter` to the previous one and `Esc` closes the bar.

See [Terminal](/docs/guides/terminal/).

## Diff

These work when a workspace is open.

| Action | Shortcut |
|---|---|
| Previous changed file | `[` |
| Next changed file | `]` |
| Mark the shown file as viewed, or take the mark away | `Shift+V` |
| Next change; twice at the last change, the next file | `F7` or `Alt+F5` |
| Previous change; twice at the first change, the previous file | `Shift+F7` or `Shift+Alt+F5` |
| Comment on the file or the selection for the agent | `Mod+Shift+A` |
| Roll back the shown file | `Mod+Alt+Z` |
| Undo the last revert in the diff (focus in the diff) | `Mod+Z` |
| Send the review comments to the agent | `Mod+Alt+Enter` |
| Draft the commit message with the agent | `Mod+Shift+G` |
| Open the file in the editor | `F4` |

`Mod+Shift+A` puts the cursor in the comment box. With lines selected in the diff, it also adds them to the comment. It works in the **Source** view of **Docs** too. In that box, `Mod+Enter` adds the comment as a draft; **Send now** sends it at once. `Mod+Shift+G` works only with the cursor in the commit box. See [Changes and history](/docs/guides/changes-and-history/).

## Find in Files

These keys work in the **Find in Files** and **Replace in Files** dialog. `Mod+Shift+F` and `Mod+Shift+H` open it; inside it they switch Replace on and off.

| Action | Shortcut |
|---|---|
| Move the row | `↑` / `↓`, `Page Up` / `Page Down` |
| Open the row | `Enter` or double click |
| Fold or open a file group | `←` / `→` |
| Search history | `Alt+↓` in the search field |
| Match case, Words, Regex | `Alt+C`, `Alt+W`, `Alt+R` on Windows and Linux; `Cmd+Alt+C` and `Cmd+Alt+R` on macOS (Words has only its button there) |
| Replace the selected row | `Mod+Shift+1` |
| Replace All | `Mod+Alt+Enter` |
| Dismiss the row, or bring it back | `Delete` (`Cmd+Backspace` on macOS) |
| Close | `Esc` |

## Editor

These work in the desktop app, in the diff and in the editor tab of an open file. Keys that edit text do nothing in the diff, which is read-only.

| Action | Shortcut |
|---|---|
| Find in the file | `Mod+F` |
| Replace in the file (editor tab) | `Mod+Alt+F`, also `Ctrl+H` on Windows and Linux |
| Go to line | `Ctrl+G` |
| Go to symbol | `Mod+Shift+O` |
| Go to declaration or usages (also `Mod+click` on a name) | `F12` |
| Show usages | `Shift+F12` |
| Go to symbol in workspace (editor tab) | `Mod+T` |
| Go back, after a jump (editor tab) | macOS `Ctrl+-`, other systems `Alt+←` |
| Go forward (editor tab) | macOS `Ctrl+Shift+-`, other systems `Alt+→` |
| Select the word at the cursor | `Mod+D` |
| Expand or shrink the selection to the syntax node | `Ctrl+Shift+↑`, `Ctrl+Shift+↓` |
| Move the line up or down | `Alt+↑`, `Alt+↓` |
| Duplicate the line down or up | `Alt+Shift+↓`, `Alt+Shift+↑` |
| Join the lines | `Ctrl+Shift+J` |
| Go to the matching bracket | `Mod+Shift+\` |
| Delete the line | `Mod+Shift+K` |
| Comment or uncomment the lines | `Mod+/` |
| Collapse or expand the change (inline diff) | `Mod+'` |

In the diff, **Go to declaration or usages** and **Show usages** work on the working tree's side, not on the last commit's side. Both are also in the right-click menu of a name, as **Go to Declaration or Usages** and **Show Usages**.

`Ctrl+G` and `Ctrl+Shift+J` are `Ctrl` on macOS too. In the find bar, `Enter` goes to the next match, `Shift+Enter` to the previous one and `Esc` closes the bar. In its **Replace** field, `Enter` replaces the match and goes to the next one, and `Mod+Enter` replaces every match.

## Command palette

| Action | Shortcut |
|---|---|
| Move in the list | `↑` `↓` |
| Open the row, or add it to Agents | `Enter`, `Shift+Enter` |
| Pick row 1 to 9 | `Alt+1` to `Alt+9` |
| Change the scope (Needs you, then each project) | `Tab` |
| Close | `Esc` |

In the palette, type `>` to search commands only and `#` to search tasks by id. See [Dashboard](/docs/guides/dashboard/#command-palette).

## Commands without a shortcut

Some commands are only in the palette (`Mod+K`, then type the name):

- **All tasks**, **Agents**
- **Show tasks as a table**, **Show tasks as a board**, **Show tasks against their stages**
- **Follow the system**, **Light**, **Dark** (theme)
- **Text size: Compact**, **Default**, **Large**
- **Add a project**, **Import GitHub issues**
- **Show the task progress**, for the open or selected task (opens the details on **Progress** and shows the terminals)
- **Show the files of the worktree**, for the open workspace (opens the details on **Files**)
- **Show the open file**, while a file is open in the editor tab
- **Mark ready**, **Block**, **Resume the agent**, **Unblock**, **Retry**, for the selected task
- **Skip the stage**, **Mark the stage as done**, **Approve the stage anyway**, **Send the task back to an earlier stage**, for the selected task in a workspace
