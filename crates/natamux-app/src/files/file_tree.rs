//! The Files tab of the details panel (`FileTree.tsx`): the worktree as a tree, read one folder at
//! a time. A click or Enter opens a file in the editor tab or folds a folder; a row can be
//! dragged onto a terminal of the same task (see `terminals/pane_drop.rs`). A right press or
//! Shift+F10 opens the row menu: Copy Path and Copy Relative Path, and Find in Folder… on a
//! folder.

use std::collections::BTreeSet;
use std::rc::Rc;

use gpui::{
    ClickEvent, ClipboardItem, Entity, FocusHandle, KeyDownEvent, ListAlignment, ListOffset,
    ListState, MouseButton, MouseDownEvent, Pixels, Point, Subscription, WeakEntity, list,
};
use natamux_proto::workspaces::files::EntryKind;
use ui::{ContextMenu, Tooltip, prelude::*};

use super::draft_store::DraftStore;
use super::explorer_tree::{
    ExplorerRow, copy_paths, first_child_key, folders_above, parent_key, root_label,
};
use super::file_reads::{FileReads, keep_open_folders, open_folders};
use super::file_search::{SearchMode, open_file_search};
use super::file_tree_rows::{RowLook, tree_row};
use crate::app::clock::now_ms;
use crate::app::dashboard::Dashboard;
use crate::app::dashboard_data::{Part, Seen};
use crate::components::menu::{MenuLayer, icon_entry};
use crate::components::skeleton::SkeletonList;
use crate::components::toast_rules::ToastTone;
use crate::sidebar::sidebar_text::{type_ahead_target, typed_word};

/// Items past the view that the list has measured too (its overdraw is about 7 rows).
const NEAR_ITEMS: usize = 4;

pub struct FileTree {
    pub(super) dashboard: Entity<Dashboard>,
    pub(super) task_id: String,
    pub(super) expanded: BTreeSet<String>,
    pub(super) reads: FileReads,
    /// The root row's name while Show root folder is on (T-0433).
    root: Option<String>,
    /// The root row's fold lives only here: `expanded` never holds "", the root that is always
    /// read.
    root_open: bool,
    /// The row the arrow keys are on.
    cursor: Option<String>,
    /// The file of the editor tab as last seen, so a new one opens its folders once.
    editor_file: Option<String>,
    focus: FocusHandle,
    /// Item 0 and the last item are 4 px spacers, so the padding scrolls with the rows.
    list: ListState,
    /// The rem size the list measured its rows at.
    rem: Pixels,
    #[cfg(test)]
    built: std::cell::Cell<usize>,
    /// The word typed for type-ahead, and when its last letter came.
    typed: (String, i64),
    drafts: Entity<DraftStore>,
    _subscriptions: Vec<Subscription>,
}

impl FileTree {
    pub fn new(
        dashboard: Entity<Dashboard>,
        task_id: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let drafts = DraftStore::global(cx);
        // The file open in the editor is View state.
        let mut seen = Seen::default();
        let subscriptions = vec![
            cx.observe(&drafts, |_, _, cx| cx.notify()),
            Dashboard::observe(&dashboard, cx, move |tree, dashboard, cx| {
                let gens = dashboard.read(cx).data.gens;
                let changed = seen.take(&gens);
                if changed.any(&[Part::View]) {
                    tree.sync_editor_file(cx);
                }
                // The switch is in View, the task's folder in Tasks.
                if changed.any_exact(&[Part::View, Part::Tasks]) {
                    tree.sync_root(cx);
                }
            }),
        ];
        let mut tree = FileTree {
            expanded: open_folders(&task_id, cx),
            dashboard,
            task_id,
            reads: FileReads::default(),
            root: None,
            root_open: true,
            cursor: None,
            editor_file: None,
            focus: cx.focus_handle().tab_stop(true),
            list: ListState::new(0, ListAlignment::Top, px(200.)),
            rem: px(0.),
            #[cfg(test)]
            built: std::cell::Cell::new(0),
            typed: (String::new(), 0),
            drafts,
            _subscriptions: subscriptions,
        };
        tree.sync_root(cx);
        tree.sync_editor_file(cx);
        tree.read_new_folders(cx);
        tree.read_changes(false, cx);
        tree
    }

    pub fn task_id(&self) -> &str {
        &self.task_id
    }

    /// `workspace.dirty`: the shown folders and the changes again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.read_all(false, cx);
    }

    /// The root row follows Show root folder and the task's folder name.
    fn sync_root(&mut self, cx: &mut Context<Self>) {
        let dashboard = self.dashboard.read(cx);
        let root = dashboard.view().show_root_folder.then(|| {
            let task = dashboard.data.task(&self.task_id);
            root_label(
                task.and_then(|task| task.workspace.as_deref()),
                &self.task_id,
            )
        });
        if root != self.root {
            self.root = root;
            self.reads.forget_rows();
            cx.notify();
        }
    }

    /// The task's full folder, as Copy Path gives it for the root row.
    fn root_path(&self, cx: &App) -> Option<String> {
        let task = self.dashboard.read(cx).data.task(&self.task_id);
        copy_paths(task.and_then(|task| task.workspace.as_deref()), "").0
    }

    /// A file opened from elsewhere shows with its folders open.
    fn sync_editor_file(&mut self, cx: &mut Context<Self>) {
        let now: Option<String> = self
            .dashboard
            .read(cx)
            .files
            .editor_file(&self.task_id)
            .map(String::from);
        if now == self.editor_file {
            return;
        }
        self.editor_file = now.clone();
        if let Some(path) = now {
            if !self.root_open {
                self.root_open = true;
                self.reads.forget_rows();
            }
            let above = folders_above(&path);
            if above.iter().any(|folder| !self.expanded.contains(folder)) {
                self.expanded.extend(above);
                self.reads.forget_rows();
                keep_open_folders(&self.task_id, &self.expanded, cx);
                self.read_new_folders(cx);
            }
            self.cursor = Some(path);
        }
        cx.notify();
    }

    fn rows(&mut self) -> Rc<Vec<ExplorerRow>> {
        let root = self.root.as_deref().map(|label| (label, self.root_open));
        self.reads.rows(&self.expanded, root)
    }

    fn toggle(&mut self, key: &str, cx: &mut Context<Self>) {
        if key.is_empty() {
            self.root_open = !self.root_open;
            self.reads.forget_rows();
            cx.notify();
            return;
        }
        if !self.expanded.remove(key) {
            self.expanded.insert(key.to_owned());
        }
        self.reads.forget_rows();
        keep_open_folders(&self.task_id, &self.expanded, cx);
        self.read_new_folders(cx);
        cx.notify();
    }

    /// Enter, Space and a click: a file opens in the editor tab, a folder folds or opens.
    fn activate(&mut self, row: &ExplorerRow, cx: &mut Context<Self>) {
        self.cursor = Some(row.key.clone());
        if row.kind == EntryKind::File {
            let (task, path) = (self.task_id.clone(), row.key.clone());
            self.dashboard
                .update(cx, |dashboard, cx| dashboard.open_file(&task, &path, cx));
        } else {
            self.toggle(&row.key, cx);
        }
        cx.notify();
    }

    fn move_to(&mut self, rows: &[ExplorerRow], index: usize, cx: &mut Context<Self>) {
        if let Some(row) = rows.get(index) {
            self.cursor = Some(row.key.clone());
            // Item 0 is the top spacer: the first and last rows reveal it and the bottom one.
            let item = match index {
                0 => 0,
                _ if index + 1 == rows.len() => index + 2,
                _ => index + 1,
            };
            self.reveal(item);
            cx.notify();
        }
    }

    /// Shows list item `item`. `scroll_to_reveal_item` knows only the items the list has
    /// measured, so an item far below the view is put at the bottom with `scroll_to`.
    fn reveal(&self, item: usize) {
        let top = self.list.logical_scroll_top().item_ix;
        let row = f32::from(self.rem) * 28. / 16.;
        let view = f32::from(self.list.viewport_bounds().size.height);
        let fit = if row > 0. { (view / row) as usize } else { 0 };
        if item <= top + fit + NEAR_ITEMS {
            self.list.scroll_to_reveal_item(item);
        } else {
            self.list.scroll_to(ListOffset {
                item_ix: item.saturating_sub(fit.saturating_sub(1)),
                offset_in_item: px(0.),
            });
        }
    }

    fn move_to_key(&mut self, rows: &[ExplorerRow], key: Option<String>, cx: &mut Context<Self>) {
        let index = key.and_then(|key| rows.iter().position(|row| row.key == key));
        if let Some(index) = index {
            self.move_to(rows, index, cx);
        }
    }

    /// The row menu at `position`; the row takes the cursor.
    fn open_row_menu(
        &mut self,
        key: &str,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.cursor = Some(key.to_owned());
        let folder = self
            .rows()
            .iter()
            .any(|row| row.key == key && matches!(row.kind, EntryKind::Folder));
        let (dashboard, task_id) = (self.dashboard.clone(), self.task_id.clone());
        let (key, focus) = (key.to_owned(), self.focus.clone());
        let menu = ContextMenu::build(window, cx, move |menu, _, cx| {
            let menu = copy_path_items(menu.context(focus), &dashboard, &task_id, &key, cx);
            if folder {
                find_in_folder_item(menu, &dashboard, &task_id, &key)
            } else {
                menu
            }
        });
        MenuLayer::open(menu, position, window, cx);
        cx.notify();
    }

    fn click(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let rows = self.rows();
        if let Some(row) = rows.iter().find(|row| row.key == key) {
            self.activate(row, cx);
        }
    }

    /// Up, Down, Home, End, Right, Left, Enter, Space and letters (`useRovingFocus`).
    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows();
        let at = self
            .cursor
            .as_ref()
            .or(self.editor_file.as_ref())
            .and_then(|key| rows.iter().position(|row| &row.key == key))
            .unwrap_or(0);
        let held = &event.keystroke.modifiers;
        if event.keystroke.key == "f10" && held.shift && !held.secondary() && !held.alt {
            let Some(key) = rows.get(at).map(|row| row.key.clone()) else {
                return;
            };
            self.open_row_menu(&key, window.mouse_position(), window, cx);
            cx.stop_propagation();
            return;
        }
        if rows.is_empty() || held.modified() {
            return;
        }
        let last = rows.len() - 1;
        let row = &rows[at];
        match event.keystroke.key.as_str() {
            "down" => self.move_to(&rows, (at + 1).min(last), cx),
            "up" => self.move_to(&rows, at.saturating_sub(1), cx),
            "home" => self.move_to(&rows, 0, cx),
            "end" => self.move_to(&rows, last, cx),
            "right" if row.expandable && !row.expanded => self.toggle(&row.key.clone(), cx),
            "right" if row.expandable => {
                self.move_to_key(&rows, first_child_key(&rows, &row.key), cx)
            }
            "left" if row.expanded => self.toggle(&row.key.clone(), cx),
            "left" => self.move_to_key(&rows, parent_key(&rows, &row.key), cx),
            "enter" | "space" => self.activate(&row.clone(), cx),
            key => return self.type_ahead(key, &rows, at, cx),
        }
        cx.stop_propagation();
    }

    fn type_ahead(&mut self, key: &str, rows: &[ExplorerRow], at: usize, cx: &mut Context<Self>) {
        let mut letters = key.chars();
        let (Some(letter), None) = (letters.next(), letters.next()) else {
            return;
        };
        if !letter.is_alphanumeric() {
            return;
        }
        let now = now_ms();
        let word = typed_word(&self.typed.0, self.typed.1, now, key);
        self.typed = (word.clone(), now);
        let labels: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
        if let Some(found) = type_ahead_target(&labels, &word, at) {
            self.move_to(rows, found, cx);
            cx.stop_propagation();
        }
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .h(rems_from_px(32.0_f32))
            .flex_none()
            .pl_3()
            .pr_1()
            .gap_2()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            .child(
                div().flex_1().min_w_0().child(
                    Label::new("Drag a file onto a terminal to type its path.")
                        .size(LabelSize::Small)
                        .color(Color::Muted)
                        .truncate(),
                ),
            )
            .child(
                IconButton::new("files-refresh", IconName::RotateCw)
                    .icon_size(IconSize::Small)
                    .icon_color(Color::Muted)
                    .tooltip(Tooltip::text("Refresh"))
                    .on_click(cx.listener(|tree, _: &ClickEvent, _, cx| tree.read_all(true, cx))),
            )
    }

    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(message) = &self.reads.root_error {
            return div()
                .p_4()
                .child(Label::new(message.clone()).color(Color::Error))
                .into_any_element();
        }
        if !self.reads.folders.contains_key("") {
            return div()
                .p_1()
                .child(SkeletonList::new(8, 28.))
                .into_any_element();
        }
        let rows = self.rows();
        if rows.is_empty() {
            return div()
                .p_3()
                .child(Label::new("No files.").color(Color::Muted))
                .into_any_element();
        }
        let count = rows.len() + 2;
        if self.list.item_count() != count {
            let top = self.list.logical_scroll_top();
            self.list.reset(count);
            self.list.scroll_to(top);
        }
        // The rows are measured once: a new text size measures them again.
        if self.rem != window.rem_size() {
            self.rem = window.rem_size();
            self.list.remeasure_items(0..count);
        }
        let items = cx.processor(|tree, index: usize, window, cx| tree.item(index, window, cx));
        v_flex()
            .id("file-tree")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .flex_1()
            .min_h_0()
            .px_1()
            .child(list(self.list.clone(), items).size_full())
            .into_any_element()
    }

    /// Item `index` of the list: a spacer at each end, else the row `index - 1`.
    fn item(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rows();
        let Some((at, row)) = index
            .checked_sub(1)
            .and_then(|at| rows.get(at).map(|row| (at, row)))
        else {
            return div().w_full().h(rems_from_px(4.0_f32)).into_any_element();
        };
        #[cfg(test)]
        self.built.set(self.built.get() + 1);
        let focused = self.focus.contains_focused(window, cx);
        let is_file = row.kind == EntryKind::File;
        let look = RowLook {
            status: self.reads.marks.files.get(&row.key).copied(),
            changed_below: if row.key.is_empty() {
                !self.reads.marks.files.is_empty()
            } else {
                self.reads.marks.folders.contains(&row.key)
            },
            unsaved: self.drafts.read(cx).file(&self.task_id, &row.key).is_some(),
            selected: is_file && self.editor_file.as_deref() == Some(row.key.as_str()),
            tree_focused: focused,
            at_cursor: focused && self.cursor.as_deref() == Some(row.key.as_str()),
            root_path: if row.key.is_empty() {
                self.root_path(cx)
            } else {
                None
            },
        };
        let (key, pressed) = (row.key.clone(), row.key.clone());
        tree_row(at, row, &self.task_id, &look, cx)
            .on_click(
                cx.listener(move |tree, _: &ClickEvent, window, cx| tree.click(&key, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |tree, event: &MouseDownEvent, window, cx| {
                    tree.open_row_menu(&pressed, event.position, window, cx)
                }),
            )
            .into_any_element()
    }
}

/// Copy Path (the full path; off while the task's folder is not known) and Copy Relative Path
/// for the worktree path `key` of a task; the root ("") has no relative path. The Changes list
/// adds them to its row menu too.
pub fn copy_path_items(
    menu: ContextMenu,
    dashboard: &Entity<Dashboard>,
    task_id: &str,
    key: &str,
    cx: &App,
) -> ContextMenu {
    let workspace = dashboard
        .read(cx)
        .data
        .task(task_id)
        .and_then(|task| task.workspace.clone());
    let (full, relative) = copy_paths(workspace.as_deref(), key);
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
    menu.item(copy_full).item(copy_relative)
}

/// T-0432: Find in Folder… opens Find in Files on the folder `key`.
fn find_in_folder_item(
    menu: ContextMenu,
    dashboard: &Entity<Dashboard>,
    task_id: &str,
    key: &str,
) -> ContextMenu {
    let (dashboard, task_id, folder) = (dashboard.clone(), task_id.to_owned(), key.to_owned());
    menu.separator()
        .entry("Find in Folder\u{2026}", None, move |window, cx| {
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
        })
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

impl Render for FileTree {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.body(window, cx);
        v_flex()
            .flex_1()
            .min_h_0()
            .child(self.header(cx))
            .child(body)
    }
}

#[cfg(test)]
#[path = "file_tree_tests.rs"]
mod tests;
