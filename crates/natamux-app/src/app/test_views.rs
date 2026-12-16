//! What a GPUI test of the app's views needs: the globals `start` sets, and a view that only
//! counts its draws. GPUI draws the root view of a window on every frame and the views above a
//! changed one; a cached view beside them is reused. So the tests check the cached views beside
//! the change.

use std::sync::Arc;

use gpui::{
    AnyView, Entity, FocusHandle, Focusable, StyleRefinement, TestAppContext, VisualTestContext,
};
use ui::prelude::*;

use super::appearance::{self, Inputs};
use super::assets::NatamuxAssets;
use super::dashboard::Dashboard;
use super::options::ThemeMode;
use super::shortcuts;
use super::source::Source;
use super::view_state::ViewState;
use crate::components::dialog::DialogLayer;
use crate::components::menu::MenuLayer;
use crate::components::popup_layer::PopupLayer;
use crate::projects::project_settings_page::ProjectSettingsPage;

/// The globals of `start`, with the app's own themes. Natamux Dark is set through the same
/// theme settings the app sets, as `--theme dark` does.
pub fn init(cx: &mut TestAppContext) {
    cx.update(|cx| init_with(ThemeMode::Dark, &ViewState::default(), cx));
}

/// `init` with another theme mode, or a view state with another UI size.
pub fn init_with(mode: ThemeMode, view: &ViewState, cx: &mut App) {
    let inputs = Inputs {
        flag: Some(mode),
        theme_name: None,
        shot: None,
    };
    appearance::init(inputs, cx);
    appearance::apply(view, cx);
    // Off by default (T-0468); the flow tests of the lookups want the code index.
    crate::files::code_index::set(true, cx);
    theme::init(NatamuxAssets, cx).expect("the bundled themes load");
    crate::components::motion::init(false, cx);
    crate::perf::overlay::init(cx);
}

/// The window of a flow test: the view under test, with the menu and the dialog layers over it,
/// as `Root` renders them.
pub struct TestRoot {
    view: AnyView,
    menus: Entity<MenuLayer>,
    dialogs: Entity<DialogLayer>,
    popups: Entity<PopupLayer>,
}

impl Render for TestRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let font = theme::setup_ui_font(window, cx);
        div()
            .size_full()
            .font(font)
            .text_color(cx.theme().colors().text)
            .child(self.view.clone())
            .child(self.menus.clone())
            .child(self.dialogs.clone())
            .child(self.popups.clone())
    }
}

/// `init`, the app's key bindings, a dashboard on the fake daemon, and an active window that
/// shows the view `build` makes under the menu and dialog layers. Every flow test runs here, in a
/// `TestAppContext`, so an entity leased twice fails the test.
pub fn init_app<V: Render>(
    cx: &mut TestAppContext,
    build: impl FnOnce(Entity<Dashboard>, &mut Window, &mut App) -> Entity<V>,
) -> (Entity<V>, Entity<Dashboard>, &mut VisualTestContext) {
    init(cx);
    cx.update(shortcuts::bind);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let shown = dashboard.clone();
    let (root, cx) = cx.add_window_view(move |window, cx| TestRoot {
        menus: MenuLayer::init(cx),
        dialogs: DialogLayer::init(cx),
        popups: PopupLayer::init(cx),
        view: build(shown, window, cx).into(),
    });
    // The window is the active one, as the app's is: focus leaving a view tells it then.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let view = root.read_with(cx, |root, _| root.view.clone().downcast::<V>());
    let Ok(view) = view else {
        unreachable!("the root shows the view `build` made");
    };
    (view, dashboard, cx)
}

/// Stands for the list or the panel a dialog opens from: it holds the focus until then.
pub struct Opener {
    pub focus: FocusHandle,
}

impl Opener {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Opener {
            focus: cx.focus_handle(),
        }
    }
}

impl Focusable for Opener {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Opener {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.focus)
    }
}

/// `init_app` on an `Opener` that has the focus, as a dialog's opener has.
pub fn init_opener(
    cx: &mut TestAppContext,
) -> (Entity<Opener>, Entity<Dashboard>, &mut VisualTestContext) {
    let (opener, dashboard, cx) = init_app(cx, |_, _, cx| cx.new(Opener::new));
    cx.update(|window, cx| window.focus(&opener.focus_handle(cx), cx));
    cx.run_until_parked();
    (opener, dashboard, cx)
}

/// The project of the fake that has a `.natamux.json`.
pub const PROJECT: &str = "natamux";

/// `init_app` on the Project settings page of `PROJECT`, once its file is read.
pub fn init_project_page(
    cx: &mut TestAppContext,
) -> (
    Entity<ProjectSettingsPage>,
    Entity<Dashboard>,
    &mut VisualTestContext,
) {
    let (page, dashboard, cx) = init_app(cx, |dashboard, window, cx| {
        cx.new(|cx| {
            let (id, name) = (PROJECT.to_owned(), PROJECT.to_owned());
            ProjectSettingsPage::new(dashboard, id, name, window, cx)
        })
    });
    cx.run_until_parked();
    (page, dashboard, cx)
}

/// Stands for the sidebar, the task list and the details panel: a cached view that shows none
/// of what changes.
pub struct Counted {
    pub draws: usize,
}

impl Render for Counted {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.draws += 1;
        div().size_full()
    }
}

pub fn cached_style() -> StyleRefinement {
    StyleRefinement::default().w_full().h(px(40.))
}
