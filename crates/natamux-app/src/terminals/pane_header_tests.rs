//! A long state text must not push the header's buttons out of the pane (T-0452). The Agents task
//! title gives room first, then the state text, then the terminal name.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Bounds, Pixels, TestAppContext, VisualTestContext};
use natamux_proto::tasks::task::TaskState;
use ui::prelude::*;

use super::{PaneHeader, PaneTitle};
use crate::app::test_views;
use crate::components::agent_badge::narrow_pane;

const LONG_STATE: &str = "Running · Bash: cd \"/Users/someone/Library/Application Support/Natamux/data/worktrees/T-0452\" && git status && git diff --stat";
/// The header's end padding.
const PAD: f32 = 4.;

#[derive(Clone, Copy)]
enum Kind {
    Workspace,
    Agents,
}

struct Host {
    width: f32,
    kind: Kind,
    state: &'static str,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let header = match self.kind {
            Kind::Workspace => PaneHeader::new(
                "pane",
                PaneTitle::Terminal("Ci cd watch · Terminal 11".into()),
            )
            .new_terminal("New terminal".into(), true, |_, _| {}),
            Kind::Agents => PaneHeader::new(
                "pane",
                PaneTitle::Task {
                    id: "T-0452".into(),
                    title: "Fix the terminal pane header when the state text is long".into(),
                    open: std::rc::Rc::new(|_: &mut Window, _: &mut App| {}),
                },
            )
            .open_workspace(|_, _| {})
            .close("Close terminal", |_, _| {}),
        };
        let header = header
            .agent_shell(Some(TaskState::Running), Some("claude".into()))
            .state_text(Some((self.state.into(), false)))
            .maximize(false, |_, _| {})
            .narrow(narrow_pane(Some(self.width), 1));
        div()
            .w(px(self.width))
            .h(px(200.))
            .flex()
            .flex_col()
            .child(header)
    }
}

struct Drawn {
    title: Bounds<Pixels>,
    state: Bounds<Pixels>,
    buttons: Bounds<Pixels>,
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} was not drawn"))
}

/// The header of key "pane" in a host `width` wide.
fn draw(width: f32, kind: Kind, state: &'static str, cx: &mut TestAppContext) -> Drawn {
    let (_host, cx) = cx.add_window_view(|_, _| Host { width, kind, state });
    cx.run_until_parked();
    Drawn {
        title: bounds(cx, "pane-pane-title"),
        state: bounds(cx, "pane-state"),
        buttons: bounds(cx, "pane-buttons"),
    }
}

/// The buttons end at the header's padding, and nothing on the left runs under them.
fn assert_buttons_inside(drawn: &Drawn, width: f32) {
    assert_eq!(drawn.buttons.right(), px(width - PAD), "buttons moved");
    assert!(
        drawn.buttons.left() >= px(0.),
        "buttons start outside the pane"
    );
    assert!(
        drawn.state.right() <= drawn.buttons.left(),
        "the state text runs under the buttons"
    );
    assert!(drawn.title.right() <= drawn.buttons.left());
}

fn close(a: Pixels, b: Pixels) -> bool {
    (f32::from(a) - f32::from(b)).abs() < 0.5
}

#[gpui::test]
fn a_long_state_keeps_the_buttons_in_a_workspace_pane(cx: &mut TestAppContext) {
    test_views::init(cx);
    let wide = draw(3000., Kind::Workspace, LONG_STATE, cx);
    let drawn = draw(600., Kind::Workspace, LONG_STATE, cx);
    assert_buttons_inside(&drawn, 600.);
    assert!(
        drawn.state.size.width < wide.state.size.width,
        "state not cut"
    );
    assert!(
        close(drawn.title.size.width, wide.title.size.width),
        "the terminal name was cut before the state text"
    );
}

#[gpui::test]
fn a_short_state_shows_in_full(cx: &mut TestAppContext) {
    test_views::init(cx);
    let wide = draw(3000., Kind::Workspace, "Done", cx);
    let drawn = draw(600., Kind::Workspace, "Done", cx);
    assert_buttons_inside(&drawn, 600.);
    assert_eq!(drawn.title, wide.title);
    assert_eq!(drawn.state, wide.state);
    assert_eq!(drawn.buttons.size, wide.buttons.size);
}

#[gpui::test]
fn the_agents_task_title_gives_room_before_the_state(cx: &mut TestAppContext) {
    test_views::init(cx);
    let wide = draw(3000., Kind::Agents, LONG_STATE, cx);
    // The width the header needs, less half the task title.
    let slack = f32::from(wide.buttons.left() - wide.state.right());
    let needed = 3000. - slack + 12.;
    let width = needed - f32::from(wide.title.size.width) / 2.;
    let drawn = draw(width, Kind::Agents, LONG_STATE, cx);
    assert_buttons_inside(&drawn, width);
    assert!(
        drawn.title.size.width < wide.title.size.width,
        "title not cut"
    );
    assert!(
        close(drawn.state.size.width, wide.state.size.width),
        "the state text was cut while the title had room"
    );
}

#[gpui::test]
fn a_very_narrow_pane_keeps_every_button(cx: &mut TestAppContext) {
    test_views::init(cx);
    for kind in [Kind::Workspace, Kind::Agents] {
        let wide = draw(3000., kind, LONG_STATE, cx);
        let drawn = draw(240., kind, LONG_STATE, cx);
        assert_buttons_inside(&drawn, 240.);
        assert_eq!(drawn.buttons.size, wide.buttons.size, "a button shrank");
        assert!(
            drawn.title.size.width < wide.title.size.width,
            "title not cut"
        );
        assert!(
            drawn.state.size.width < wide.state.size.width,
            "state not cut"
        );
    }
}
