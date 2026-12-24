//! The menu bar of Windows and Linux, in the title bar (T-0364). gpui keeps `set_menus` there
//! but draws no menu, so the app draws one, as Zed's `ApplicationMenu` does: a button per menu,
//! each opening the items of `shortcuts::menu_rows` through the menu layer. While one is open, a
//! hover on another button opens that one.

use std::cell::{Cell, RefCell};

use gpui::{
    Action, Bounds, FocusHandle, Global, MenuItem, MouseButton, Point, WeakEntity, canvas, point,
};
use ui::{ContextMenu, ContextMenuEntry, IconPosition, prelude::*};

use super::command_types::MenuName;
use super::shortcuts::menu_rows;
use super::title_bar::title_bar_height;
use crate::components::icons::icon_path;
use crate::components::menu::MenuLayer;

#[derive(Default)]
struct MenuBar {
    /// Each button's bounds from the last frame, in `MenuName::ALL` order, to open under it.
    buttons: [Cell<Option<Bounds<Pixels>>>; 5],
    /// The menu bar menu opened last. It is the open one while the menu layer still shows it.
    open: RefCell<Option<(MenuName, WeakEntity<ContextMenu>)>>,
    /// The press on a button closed that button's menu, so its click must not open it again.
    skip_click: Cell<bool>,
    /// The `menu-bar` shot shows the row on macOS too.
    forced: Cell<bool>,
    /// The root view's focus, which every app-wide action reaches.
    root_focus: RefCell<Option<FocusHandle>>,
}

impl Global for MenuBar {}

fn bar(cx: &mut App) -> &MenuBar {
    if !cx.has_global::<MenuBar>() {
        cx.set_global(MenuBar::default());
    }
    cx.global::<MenuBar>()
}

/// macOS has the system menu bar; elsewhere the title bar draws this one.
pub fn menu_row_shown(cx: &App) -> bool {
    cfg!(not(target_os = "macos"))
        || cx
            .try_global::<MenuBar>()
            .is_some_and(|bar| bar.forced.get())
}

/// For the `menu-bar` shot and tests: the row shows on macOS too.
pub fn force_menu_row(cx: &mut App) {
    bar(cx).forced.set(true);
    // The title bar is a cached view: draw it again with the row.
    cx.refresh_windows();
}

/// The root view tells its focus, for items whose opener focus is gone.
pub fn set_root_focus(focus: FocusHandle, cx: &mut App) {
    *bar(cx).root_focus.borrow_mut() = Some(focus);
}

fn root_focus(cx: &App) -> Option<FocusHandle> {
    cx.try_global::<MenuBar>()
        .and_then(|bar| bar.root_focus.borrow().clone())
}

/// Where an item's action starts: the opener while it reaches the action. A focus that is no
/// longer drawn (or none) starts it at the window's root node, above every handler, so the
/// action would do nothing (T-0368); the root view's focus takes it then.
pub fn action_focus(
    context: Option<&FocusHandle>,
    action: &dyn Action,
    window: &Window,
    cx: &App,
) -> Option<FocusHandle> {
    let reaches = |focus: &&FocusHandle| window.is_action_available_in(action, focus);
    if let Some(focus) = context.filter(reaches) {
        return Some(focus.clone());
    }
    root_focus(cx)
        .filter(|focus| reaches(&focus))
        .or_else(|| context.cloned())
}

/// Runs the action of a picked menu entry from where the menu was opened. Sent from the closing
/// menu, it would not reach the root view's handlers.
pub fn send_from_menu(action: &dyn Action, window: &mut Window, cx: &mut App) {
    let context = MenuLayer::opener(cx).or_else(|| window.focused(cx));
    send_from(context.as_ref(), action, window, cx);
}

fn send_from(
    context: Option<&FocusHandle>,
    action: &dyn Action,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(focus) = action_focus(context, action, window, cx) {
        window.focus(&focus, cx);
    }
    window.dispatch_action(action.boxed_clone(), cx);
}

/// The menu bar menu that shows now.
pub fn open_menu_name(cx: &App) -> Option<MenuName> {
    let bar = cx.try_global::<MenuBar>()?;
    let open = bar.open.borrow();
    let (name, menu) = open.as_ref()?;
    let menu = menu.upgrade()?;
    MenuLayer::is_showing(&menu, cx).then_some(*name)
}

fn index_of(name: MenuName) -> usize {
    MenuName::ALL
        .iter()
        .position(|each| *each == name)
        .unwrap_or_default()
}

/// Opens the menu `name` with its top left corner at `position`: the items of the macOS menu.
pub fn open_app_menu(name: MenuName, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    // A menu opened over another keeps the first one's opener, as the menu layer does.
    let context = MenuLayer::opener(cx).or_else(|| window.focused(cx));
    let items = menu_rows(name);
    let menu = ContextMenu::build(window, cx, move |menu, _, _| {
        let menu = menu.when_some(context.clone(), |menu, focus| menu.context(focus));
        items.into_iter().fold(menu, |menu, (item, id)| match item {
            MenuItem::Separator => menu.separator(),
            MenuItem::Action {
                name,
                action,
                checked,
                disabled,
                ..
            } => {
                let entry = entry(name, action, checked, disabled, context.clone());
                let icon = id.and_then(command_icon);
                menu.item(entry.when_some(icon, |entry, icon| {
                    entry
                        .custom_icon_path(icon_path(icon))
                        .icon_color(Color::Muted)
                }))
            }
            _ => menu,
        })
    });
    *bar(cx).open.borrow_mut() = Some((name, menu.downgrade()));
    MenuLayer::open(menu, position, window, cx);
}

fn entry(
    label: SharedString,
    action: Box<dyn Action>,
    checked: bool,
    disabled: bool,
    context: Option<FocusHandle>,
) -> ContextMenuEntry {
    let run = action.boxed_clone();
    ContextMenuEntry::new(label)
        .action(action)
        .disabled(disabled)
        .when(checked, |entry| entry.toggleable(IconPosition::Start, true))
        .handler(move |window, cx| send_from(context.as_ref(), run.as_ref(), window, cx))
}

/// The icon of a menu bar command, by `icons::icon_path` name. Every row shows one (T-0430).
fn command_icon(id: &str) -> Option<&'static str> {
    let icon = match id {
        "app.settings" => "settings",
        "app.whats-new" => "sparkles",
        "app.update-check" => "download",
        "app.update-auto" => "clock",
        "app.update-restart" => "rotate-ccw",
        "app.quit" => "x",
        "view.tasks" => "list-todo",
        "view.agents" => "bot",
        "view.table" => "rows-3",
        "view.board" => "columns-3",
        "view.progress" => "list-checks",
        "sidebar.toggle" => "panel-left",
        "details.toggle" => "panel-right",
        "tab.editor" => "file-code",
        "files.show" => "folder-tree",
        "files.open-by-name" => "file-text",
        "editor.show-usages" => "list-tree",
        "files.find-in-files" => "search",
        "files.replace-in-files" => "pencil",
        "zoom.in" => "plus",
        "zoom.out" => "minus",
        "zoom.reset" => "search",
        "progress.show" => "list-tree",
        "task.commit" => "circle-dot",
        "stage.approve" => "shield",
        "stage.report" => "check",
        "stage.skip" => "chevron-right",
        "stage.send-back" => "undo-2",
        "tools.perf-overlay" => "eye",
        "tools.save-perf" => "save",
        "tools.bench" => "play",
        "tools.stop-bench" => "circle-pause",
        "tools.ime-check" => "keyboard",
        "tools.close" => "terminal",
        _ => return None,
    };
    Some(icon)
}

/// Opens the menu `name` under its button.
pub fn open_under(name: MenuName, window: &mut Window, cx: &mut App) {
    let left = cx
        .try_global::<MenuBar>()
        .and_then(|bar| bar.buttons[index_of(name)].get())
        .map_or(px(8.), |bounds| bounds.origin.x);
    let position = point(left, title_bar_height(window));
    open_app_menu(name, position, window, cx);
}

fn menu_button(index: usize, name: MenuName) -> impl IntoElement {
    let title = name.title();
    div()
        .id(SharedString::from(format!("menu-bar-{title}")))
        .relative()
        .debug_selector(move || format!("MENU_BAR-{title}"))
        // The menu's press outside closes it before this click; remember that it was this one.
        // The press is not the title bar's: it must not arm a window move (macOS shot).
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            let was_open = open_menu_name(cx) == Some(name);
            bar(cx).skip_click.set(was_open);
            cx.stop_propagation();
        })
        .on_hover(move |hovered, window, cx| {
            if *hovered && open_menu_name(cx).is_some_and(|open| open != name) {
                open_under(name, window, cx);
            }
        })
        .child(
            Button::new(
                SharedString::from(format!("menu-bar-button-{title}")),
                title,
            )
            .style(ButtonStyle::Subtle)
            .label_size(LabelSize::Small)
            .on_click(move |_, window, cx| {
                if !bar(cx).skip_click.take() {
                    open_under(name, window, cx);
                }
            }),
        )
        .child(
            canvas(
                move |bounds, _, cx| {
                    if let Some(bar) = cx.try_global::<MenuBar>() {
                        bar.buttons[index].set(Some(bounds));
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full(),
        )
}

/// The buttons, one per menu, in the macOS order.
pub fn menu_row(cx: &mut App) -> impl IntoElement + use<> {
    // The buttons write their bounds into it while they are drawn.
    bar(cx);
    h_flex().flex_none().gap_0p5().children(
        MenuName::ALL
            .into_iter()
            .enumerate()
            .map(|(index, name)| menu_button(index, name)),
    )
}

#[cfg(test)]
#[path = "menu_bar_tests.rs"]
mod tests;
