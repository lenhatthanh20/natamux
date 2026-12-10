//! The tabs of the open files over the editor (T-0220): one per file, in the order they opened,
//! the active one selected. Tabs that do not fit wrap to the next row instead of scrolling
//! sideways; past `MAX_ROWS` rows the strip scrolls down, so the editor keeps its height. A right
//! click on a tab opens its menu (T-0402).

use gpui::{ClickEvent, Div, Entity, MouseButton, MouseDownEvent, Pixels, Point, Stateful};
use ui::{ContextMenu, Tab, TabPosition, Tooltip, prelude::*};

use super::draft_store::DraftStore;
use super::file_editor::close_file_asking;
use super::file_icon_view::file_icon;
use super::file_tree_menu::copy_path_items;
use super::open_files::tab_labels;
use crate::app::dashboard::Dashboard;
use crate::components::colors::signal;
use crate::components::menu::{MenuLayer, icon_entry};

const MAX_ROWS: f32 = 4.;
/// A longer name truncates.
const NAME_WIDTH: f32 = 200.;

pub fn file_tab_strip(dashboard: &Entity<Dashboard>, task_id: &str, cx: &mut App) -> Stateful<Div> {
    let store = DraftStore::global(cx);
    let cx: &App = cx;
    let files = &dashboard.read(cx).files;
    let paths = files.editor_files(task_id).to_vec();
    let active = files.editor_file(task_id).map(String::from);
    let active_at = paths
        .iter()
        .position(|path| Some(path) == active.as_ref())
        .unwrap_or(0);
    let last = paths.len().saturating_sub(1);
    let colors = cx.theme().colors();
    let tabs: Vec<AnyElement> = tab_labels(&paths)
        .into_iter()
        .zip(paths.iter().cloned())
        .enumerate()
        .map(|(index, ((name, folder), path))| {
            let position = match index {
                0 => TabPosition::First,
                _ if index == last => TabPosition::Last,
                _ => TabPosition::Middle(index.cmp(&active_at)),
            };
            let tab = FileTab {
                index,
                name,
                folder,
                has_draft: store.read(cx).file(task_id, &path).is_some(),
                path,
                position,
                active: index == active_at,
            };
            file_tab(dashboard, task_id, tab, cx)
        })
        .collect();
    h_flex()
        .id("file-tabs")
        .flex_none()
        .flex_wrap()
        .w_full()
        .max_h(Tab::container_height(cx) * MAX_ROWS)
        .overflow_y_scroll()
        .bg(colors.tab_bar_background)
        .children(tabs)
        // As Zed's tab bar: the rest of the last row carries the line under the tabs.
        .child(
            div()
                .flex_1()
                .h(Tab::container_height(cx))
                .border_b_1()
                .border_color(colors.border),
        )
}

/// What one tab shows.
struct FileTab {
    index: usize,
    name: String,
    /// The folder, when another open file has the same name.
    folder: Option<String>,
    path: String,
    position: TabPosition,
    active: bool,
    has_draft: bool,
}

/// One tab: the file icon, the name, a dot for an unsaved edit and the close button. A click
/// shows the file; a right click opens the tab's menu.
fn file_tab(dashboard: &Entity<Dashboard>, task_id: &str, tab: FileTab, cx: &App) -> AnyElement {
    let FileTab { index, path, .. } = tab;
    let label = h_flex()
        .min_w_0()
        .max_w(px(NAME_WIDTH))
        .gap_1()
        .child(Label::new(tab.name).size(LabelSize::Small).truncate())
        .children(tab.folder.map(|folder| {
            Label::new(folder)
                .size(LabelSize::XSmall)
                .color(Color::Muted)
                .truncate()
        }))
        .children(tab.has_draft.then(|| {
            div()
                .flex_none()
                .size(px(6.))
                .rounded_full()
                .bg(signal(cx).fg)
        }));
    let file = (dashboard.clone(), task_id.to_owned(), path.clone());
    let (closes, opens, menus) = (file.clone(), file.clone(), file);
    let close = IconButton::new(("file-tab-close", index), IconName::Close)
        .icon_size(IconSize::XSmall)
        .icon_color(Color::Muted)
        .tooltip(Tooltip::text("Close the file"))
        .on_click(move |_: &ClickEvent, window, cx| {
            let (dashboard, task, path) = closes.clone();
            close_file_asking(dashboard, task, path, window, cx)
        });
    let shown = Tab::new(("file-tab", index))
        .position(tab.position)
        .toggle_state(tab.active)
        .start_slot(file_icon(&path, cx))
        .end_slot(close)
        .child(label)
        .tooltip(Tooltip::text(path))
        .on_click(move |_: &ClickEvent, _, cx| {
            let (dashboard, task, path) = &opens;
            dashboard.update(cx, |dashboard, cx| dashboard.open_file(task, path, cx))
        });
    div()
        .flex_none()
        .on_mouse_down(
            MouseButton::Right,
            move |event: &MouseDownEvent, window, cx| {
                let (dashboard, task, path) = &menus;
                open_tab_menu(
                    dashboard,
                    (task.as_str(), path.as_str()),
                    event.position,
                    window,
                    cx,
                )
            },
        )
        .child(shown)
        .into_any_element()
}

/// The menu of the tab of `path`: Close, Close Others, Close to the Right, then the two Copy Path
/// items of the Files tree.
pub fn open_tab_menu(
    dashboard: &Entity<Dashboard>,
    (task_id, path): (&str, &str),
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let file = (dashboard.clone(), task_id.to_owned(), path.to_owned());
    let menu = ContextMenu::build(window, cx, move |menu, _, cx| {
        let (close, others, right) = (file.clone(), file.clone(), file.clone());
        let menu = menu
            .item(icon_entry("Close", "x").handler(move |window, cx| {
                let (dashboard, task, path) = close.clone();
                close_file_asking(dashboard, task, path, window, cx)
            }))
            .item(icon_entry("Close Others", "minus").handler(move |_, cx| {
                let (dashboard, task, path) = &others;
                dashboard.update(cx, |dashboard, cx| {
                    dashboard.close_other_files(task, path, false, cx)
                })
            }))
            .item(
                icon_entry("Close to the Right", "chevron-right").handler(move |_, cx| {
                    let (dashboard, task, path) = &right;
                    dashboard.update(cx, |dashboard, cx| {
                        dashboard.close_other_files(task, path, true, cx)
                    })
                }),
            )
            .separator();
        copy_path_items(menu, &file.0, &file.1, &file.2, cx)
    });
    MenuLayer::open(menu, position, window, cx);
}
