//! The file panel of the Changes tab (`ChangedFiles.tsx`, `ChangedRow.tsx`): the header with the
//! counts and its buttons, the files as a list or a tree, their row menu (Copy Path, Copy
//! Relative Path, Rollback…), the keys of the tree. It shows in main or in the details panel, so
//! a row also makes main show Changes.
//! The picker of the narrow layout and the rows' parts are in `changes_rows.rs`.

use std::collections::BTreeSet;

use gpui::{ClickEvent, KeyDownEvent, ListOffset, MouseButton, MouseDownEvent, Point, list};
use natamux_proto::workspaces::workspace::ChangeEntry;
use ui::{ContextMenu, ContextMenuEntry, Disclosure, Tooltip, prelude::*};

use super::ChangesView;
use super::kept::{RowFacts, RowNode};
use super::rows::{counts_label, file_row, zed_button};
use super::scope::ROLLBACK_OFF;
use crate::app::view_rules::WorkspaceTab;
use crate::components::colors::change_color;
use crate::components::icons::icon_path;
use crate::components::menu::MenuLayer;
use crate::components::resize_rules::Limits;
use crate::components::text_size::{TREE_ROW_HEIGHT, row_text};
use crate::components::toast_rules::ToastTone;
use crate::components::toasts::toast;
use crate::files::file_icon_view::folder_icon;
use crate::files::file_tree_menu::copy_path_items;
use crate::git::change_rules::{status_tone, viewed_label};
use crate::git::change_tree::{FileViewMode, total_counts};
use crate::git::diff_rules::COUNTS_FROM;
use crate::git::rollback_dialog;
use crate::git::rollback_rules::rollback_offer;
use crate::terminals::pane_header::icon_button;

/// Items past the view that the list has measured too (its overdraw is about 7 rows).
const NEAR_ITEMS: usize = 4;

/// What the rows of a frame show, set by `render_files` for the rows the list builds.
#[derive(Default)]
pub(in crate::git) struct RowLook {
    shown: Option<String>,
    /// The row with the focus ring, while the list has the focus.
    pub(super) cursor: Option<String>,
    counts_shown: bool,
}

/// The file panel's width (`useStoredWidth('natamux.files-width', 260, 200, 420)`).
pub const FILES_LIMITS: Limits = Limits {
    min: 200.,
    max: 420.,
    default: 260.,
    collapse_below: None,
};

impl ChangesView {
    fn set_folded(&mut self, folded: BTreeSet<String>, cx: &mut Context<Self>) {
        // A fold that hides the cursor row puts the cursor on the folder in its place.
        let hiding = self
            .cursor
            .as_deref()
            .and_then(|key| self.folder_hiding(key, &folded));
        if hiding.is_some() {
            self.cursor = hiding;
        }
        if let Some(id) = self.task_id.clone() {
            self.folded.insert(id, folded);
        }
        cx.notify();
    }

    pub(super) fn toggle_folder(&mut self, key: &str, cx: &mut Context<Self>) {
        let mut folded = self.folded_now();
        if !folded.remove(key) {
            folded.insert(key.to_owned());
        }
        self.set_folded(folded, cx);
    }

    pub(super) fn fold_all(&mut self, fold: bool, cx: &mut Context<Self>) {
        let keys = self
            .list
            .as_deref()
            .map(|list| self.kept.folder_keys(list).to_vec())
            .unwrap_or_default();
        let folded = if fold {
            keys.into_iter().collect()
        } else {
            BTreeSet::new()
        };
        self.set_folded(folded, cx);
    }

    /// A click or Enter on a row: a file shows, a folder folds or opens.
    fn activate(&mut self, row: &RowFacts, cx: &mut Context<Self>) {
        self.cursor = Some(row.key.clone());
        match &row.node {
            RowNode::File(file) => {
                self.pick(&file.entry.path.clone(), cx);
                // A row in the panel must also cover the terminals in main.
                self.dashboard.update(cx, |dashboard, cx| {
                    dashboard.pick_tab(WorkspaceTab::Changes, cx)
                });
            }
            RowNode::Folder(_) => self.toggle_folder(&row.key, cx),
        }
    }

    pub(super) fn open_rollback(
        &mut self,
        files: Vec<ChangeEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if files.is_empty() {
            return;
        }
        // The key asks for it here too.
        if self.is_whole_branch() {
            return toast(ROLLBACK_OFF, ToastTone::Info, cx);
        }
        rollback_dialog::open(&self.dashboard, self.workspace.clone(), files, window, cx);
    }

    fn open_row_menu(
        &mut self,
        node: &RowNode,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let offer = (!self.is_whole_branch()).then(|| rollback_offer(self.row_entries(node)));
        let this = cx.weak_entity();
        let focus = self.files_focus.clone();
        let name = node.name().to_owned();
        let path = match node {
            RowNode::File(file) => file.entry.path.clone(),
            RowNode::Folder(folder) => folder.key.clone(),
        };
        let (dashboard, task_id) = (self.dashboard.clone(), self.task_id.clone());
        let menu = ContextMenu::build(window, cx, move |menu, _, cx| {
            let menu = menu.context(focus).header(format!("Actions for {name}"));
            let menu = match &task_id {
                Some(task_id) => copy_path_items(menu, &dashboard, task_id, &path, cx),
                None => menu,
            };
            let Some(offer) = offer else {
                return menu;
            };
            let menu = match &task_id {
                Some(_) => menu.separator(),
                None => menu,
            };
            let entry = ContextMenuEntry::new("Rollback…")
                .custom_icon_path(icon_path("undo-2"))
                .icon_position(IconPosition::Start)
                .icon_color(Color::Muted)
                .disabled(offer.off_reason.is_some())
                .handler(move |window, cx| {
                    let files = offer.entries.clone();
                    this.update(cx, |view, cx| view.open_rollback(files, window, cx))
                        .ok();
                });
            let menu = menu.item(entry);
            match offer.off_reason {
                Some(reason) => menu.label(reason),
                None => menu,
            }
        });
        MenuLayer::open(menu, position, window, cx);
    }

    /// Arrow keys, Home, End, Enter, Space and type-ahead, as in VS Code; Shift+F10 opens the
    /// row menu. `[` and `]` are not type-ahead: they step files.
    fn on_files_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        if rows.is_empty() {
            return;
        }
        let at = self
            .cursor
            .as_ref()
            .and_then(|key| rows.iter().position(|row| &row.key == key))
            .unwrap_or(0);
        let key = event.keystroke.key.as_str();
        let target = match key {
            "down" => Some((at + 1).min(rows.len() - 1)),
            "up" => Some(at.saturating_sub(1)),
            "home" => Some(0),
            "end" => Some(rows.len() - 1),
            _ => None,
        };
        let row = &rows[at];
        match key {
            _ if target.is_some() => {
                if let Some(target) = target {
                    self.activate_or_move(&rows[target], cx);
                }
            }
            "right" if row.expanded => self.move_cursor(rows.get(at + 1), cx),
            "right" | "left" if matches!(row.node, RowNode::Folder(_)) => {
                if (key == "right") != row.expanded {
                    self.toggle_folder(&row.key.clone(), cx);
                }
            }
            "enter" | "space" => self.activate(row, cx),
            "f10" if event.keystroke.modifiers.shift => {
                self.open_row_menu(&row.node, window.mouse_position(), window, cx)
            }
            _ => return self.type_ahead(key, &rows, at, cx),
        }
        self.reveal_cursor(cx);
        cx.stop_propagation();
    }

    /// Scrolls the list so the cursor row shows; the first and the last row bring their spacer.
    fn reveal_cursor(&mut self, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let Some(at) = self
            .cursor
            .as_ref()
            .and_then(|key| rows.iter().position(|row| &row.key == key))
        else {
            return;
        };
        let item = match at {
            0 => 0,
            _ if at + 1 == rows.len() => at + 2,
            _ => at + 1,
        };
        // `scroll_to_reveal_item` knows only the items the list has measured, so an item far
        // below the view is put at the bottom with `scroll_to`.
        let top = self.file_list.logical_scroll_top().item_ix;
        let row = f32::from(self.list_rem) * TREE_ROW_HEIGHT / 16.;
        let view = f32::from(self.file_list.viewport_bounds().size.height);
        let fit = if row > 0. { (view / row) as usize } else { 0 };
        if item <= top + fit + NEAR_ITEMS {
            self.file_list.scroll_to_reveal_item(item);
        } else {
            self.file_list.scroll_to(ListOffset {
                item_ix: item.saturating_sub(fit.saturating_sub(1)),
                offset_in_item: px(0.),
            });
        }
        cx.notify();
    }

    /// Moving onto a file shows it, as a picker does; a folder only takes the cursor.
    fn activate_or_move(&mut self, row: &RowFacts, cx: &mut Context<Self>) {
        match &row.node {
            RowNode::File(_) => self.activate(row, cx),
            RowNode::Folder(_) => self.move_cursor(Some(row), cx),
        }
    }

    fn move_cursor(&mut self, row: Option<&RowFacts>, cx: &mut Context<Self>) {
        if let Some(row) = row {
            self.cursor = Some(row.key.clone());
            cx.notify();
        }
    }

    fn type_ahead(&mut self, key: &str, rows: &[RowFacts], at: usize, cx: &mut Context<Self>) {
        let mut letters = key.chars();
        let (Some(letter), None) = (letters.next(), letters.next()) else {
            return;
        };
        if !letter.is_alphanumeric() {
            return;
        }
        let found = (1..=rows.len())
            .map(|step| &rows[(at + step) % rows.len()])
            .find(|row| {
                row.node
                    .name()
                    .to_lowercase()
                    .starts_with(letter.to_ascii_lowercase())
            });
        if let Some(row) = found {
            self.activate_or_move(row, cx);
            self.reveal_cursor(cx);
            cx.stop_propagation();
        }
    }

    pub(super) fn render_files(
        &mut self,
        panel: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rows = self.rows(cx);
        let count = rows.len() + 2;
        let focused = self.files_focus.contains_focused(window, cx);
        self.row_look = RowLook {
            shown: self.shown_path(cx),
            cursor: focused.then(|| self.cursor_row(&rows)).flatten(),
            counts_shown: panel >= COUNTS_FROM,
        };
        let comments = self.render_comments(cx);
        if self.file_list.item_count() != count {
            let top = self.file_list.logical_scroll_top();
            self.file_list.reset(count);
            self.file_list.scroll_to(top);
        }
        // The rows are measured once: a new text size measures them again.
        if self.list_rem != window.rem_size() {
            self.list_rem = window.rem_size();
            self.file_list.remeasure_items(0..count);
        }
        let items = cx.processor(|view, index: usize, _, cx| view.file_item(index, cx));
        v_flex()
            .flex_1()
            .min_h_0()
            .child(self.render_header(cx))
            .child(
                v_flex()
                    .id("changed-files")
                    .track_focus(&self.files_focus)
                    .on_key_down(cx.listener(Self::on_files_key))
                    .flex_1()
                    // The old p_1 kept a squeezed box 8 px high; the spacers moved it into the list.
                    .min_h(rems_from_px(8.0_f32))
                    .px_1()
                    .child(list(self.file_list.clone(), items).size_full()),
            )
            .child(comments)
    }

    /// Item `index` of the list: a spacer at each end, else the row `index - 1`.
    fn file_item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.rows(cx);
        let Some(row) = index.checked_sub(1).and_then(|at| rows.get(at)) else {
            return div().w_full().h(rems_from_px(4.0_f32)).into_any_element();
        };
        #[cfg(test)]
        self.built.set(self.built.get() + 1);
        let look = &self.row_look;
        let (shown, cursor, counts_shown) = (&look.shown, &look.cursor, look.counts_shown);
        self.render_row(index - 1, row.clone(), shown, cursor, counts_shown, cx)
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let list = self.list.as_deref().unwrap_or_default();
        let tree = self.mode(cx) == FileViewMode::Tree;
        let has_folders = list.iter().any(|entry| entry.path.contains('/'));
        // Only the tree's button reads it: the list must not build the tree after each update.
        let any_open = tree && self.any_folder_open(list);
        let totals = total_counts(list).map(|counts| {
            h_flex()
                .id("changes-totals")
                .gap_1()
                .tooltip(Tooltip::text(format!(
                    "{} lines added, {} removed",
                    counts.added, counts.removed
                )))
                .child(counts_label(counts.added, counts.removed, cx))
        });
        let fold = tree.then(|| {
            let (icon, tip) = if any_open {
                (IconName::ChevronDownUp, "Collapse all folders")
            } else {
                (IconName::ChevronUpDown, "Expand all folders")
            };
            zed_button("changes-fold-all", icon)
                .disabled(!has_folders)
                .tooltip(Tooltip::text(tip))
                .on_click(
                    cx.listener(move |view, _: &ClickEvent, _, cx| view.fold_all(any_open, cx)),
                )
        });
        let rollback = (!self.is_whole_branch()).then(|| {
            icon_button("changes-rollback", "undo-2")
                .disabled(list.is_empty())
                .tooltip(Tooltip::text("Rollback… (Mod+Alt+Z)"))
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    view.open_rollback(view.list.clone().unwrap_or_default(), window, cx)
                }))
        });
        h_flex()
            .h(rems_from_px(32.0_f32))
            .flex_none()
            .px_2()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().colors().border)
            .child(
                Label::new(viewed_label(self.viewed.count(list), list.len()))
                    .size(LabelSize::Small)
                    .color(Color::Muted),
            )
            .children(totals)
            .child(div().flex_1())
            .children(fold)
            .child(
                icon_button("changes-view-mode", "list-tree")
                    .toggle_state(tree)
                    .tooltip(Tooltip::text("View as tree"))
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                        let next = if tree {
                            FileViewMode::List
                        } else {
                            FileViewMode::Tree
                        };
                        view.dashboard
                            .update(cx, |dashboard, cx| dashboard.set_changes_view(next, cx));
                    })),
            )
            .children(rollback)
            .child(
                icon_button("changes-refresh", "rotate-ccw")
                    .tooltip(Tooltip::text("Refresh (Shift+R)"))
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.refresh(cx))),
            )
    }

    fn render_row(
        &self,
        index: usize,
        row: RowFacts,
        shown: &Option<String>,
        cursor: &Option<String>,
        counts_shown: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let picked =
            matches!(&row.node, RowNode::File(file) if Some(&file.entry.path) == shown.as_ref());
        let at_cursor = cursor.as_deref() == Some(row.key.as_str());
        let indent = if self.mode(cx) == FileViewMode::Tree {
            12. * row.depth as f32
        } else {
            0.
        };
        let content = match &row.node {
            RowNode::File(file) => {
                let mark = self.viewed.mark(&file.entry.path);
                file_row(&file.entry, self.mode(cx), counts_shown, mark, cx)
            }
            RowNode::Folder(folder) => {
                let counts = (!row.expanded)
                    .then(|| folder.added.zip(folder.removed))
                    .flatten()
                    .filter(|_| counts_shown)
                    .map(|(added, removed)| counts_label(added, removed, cx));
                h_flex()
                    .w_full()
                    .gap_1()
                    .min_w_0()
                    .child(Disclosure::new(("folder", index), row.expanded))
                    .child(folder_icon())
                    .child(
                        div()
                            .min_w_0()
                            .flex_shrink(1.)
                            .child(Label::new(folder.name.clone()).size(row_text()).truncate()),
                    )
                    .child(
                        div().flex_none().child(
                            Label::new(folder.file_count.to_string())
                                .size(LabelSize::XSmall)
                                .color(Color::Muted),
                        ),
                    )
                    .child(div().flex_1())
                    .children(counts)
                    .child(
                        div()
                            .size(rems_from_px(6.0_f32))
                            .rounded_full()
                            .bg(change_color(status_tone(folder.status), cx)),
                    )
                    .into_any_element()
            }
        };
        let node = row.node.clone();
        h_flex()
            .id(SharedString::from(format!("changed-row-{}", row.key)))
            // A list item is laid out on its own: without the width it takes its content's.
            .w_full()
            .h(rems_from_px(TREE_ROW_HEIGHT))
            .pl(px(6. + indent))
            .pr_1p5()
            .rounded_sm()
            .cursor_pointer()
            .when(picked, |this| this.bg(colors.ghost_element_selected))
            .when(at_cursor, |this| {
                this.border_1().border_color(colors.border_focused)
            })
            .hover(|this| this.bg(colors.ghost_element_hover))
            .child(content)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| view.activate(&row, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    view.open_row_menu(&node, event.position, window, cx)
                }),
            )
            .into_any_element()
    }
}
