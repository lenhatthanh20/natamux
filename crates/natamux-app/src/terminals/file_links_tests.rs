//! Cmd+hover and Cmd+click on a path in the output, from the pointer to the editor tab.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    Entity, Focusable, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, TestAppContext, VisualTestContext, point,
};
use ui::prelude::*;

use super::connect_files;
use crate::app::dashboard::Dashboard;
use crate::app::source::Source;
use crate::app::test_views;
use crate::app::window::flow_tests::root;
use crate::terminals::remote_terminal::{RemoteTerminal, Target};
use crate::terminals::terminal_cache::TerminalCache;
use crate::terminals::terminal_screen::terminal_screen;

/// A task of the fake daemon whose worktree has `src/cart.ts`.
const TASK: &str = "T-0143";

struct Host {
    terminal: Entity<RemoteTerminal>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(640.))
            .h(px(340.))
            .child(terminal_screen(&self.terminal, false, cx))
    }
}

/// A terminal of `TASK` with `text` alone on its screen.
fn open<'a>(
    text: &str,
    cx: &'a mut TestAppContext,
) -> (
    Entity<RemoteTerminal>,
    Entity<Dashboard>,
    &'a mut VisualTestContext,
) {
    let (host, dashboard, cx) = test_views::init_app(cx, |dashboard, window, cx| {
        cx.new(|cx| {
            let target = Target {
                task_id: TASK.into(),
                terminal: "1".into(),
            };
            let source = Arc::new(Source::FakeDaemon);
            let terminal = cx.new(|cx| RemoteTerminal::new(source, target, window, cx));
            connect_files(&terminal, &dashboard, cx);
            Host { terminal }
        })
    });
    let terminal = host.read_with(cx, |host, _| host.terminal.clone());
    settle(cx);
    let screen = terminal.read_with(cx, |terminal, _| terminal.terminal().clone());
    let output = format!("\x1b[2J\x1b[H{text}");
    screen.update(cx, |screen, cx| screen.write_output(output.as_bytes(), cx));
    settle(cx);
    (terminal, dashboard, cx)
}

/// A test window draws only when asked, and the screen's pace has a timer.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.executor().advance_clock(Duration::from_millis(300));
    }
    cx.run_until_parked();
}

/// The middle of a cell of the first row.
fn cell(
    terminal: &Entity<RemoteTerminal>,
    column: usize,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    terminal.read_with(cx, |terminal, cx| {
        let grid = terminal.terminal().read(cx).last_content().terminal_bounds;
        point(
            grid.area.origin.x + grid.cell_width * (column as f32 + 0.5),
            grid.area.origin.y + grid.cell_height * 0.5,
        )
    })
}

/// Cmd on macOS, Ctrl elsewhere.
fn held() -> Modifiers {
    let mac = cfg!(target_os = "macos");
    Modifiers {
        platform: mac,
        control: !mac,
        ..Modifiers::default()
    }
}

fn hover(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_event(MouseMoveEvent {
        position: at,
        modifiers: held(),
        pressed_button: None,
    });
    settle(cx);
}

fn click(at: Point<Pixels>, modifiers: Modifiers, cx: &mut VisualTestContext) {
    cx.simulate_event(MouseDownEvent {
        position: at,
        modifiers,
        button: MouseButton::Left,
        click_count: 1,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position: at,
        modifiers,
        button: MouseButton::Left,
        click_count: 1,
    });
    settle(cx);
}

/// The link the screen underlines.
fn underlined(terminal: &Entity<RemoteTerminal>, cx: &mut VisualTestContext) -> Option<String> {
    terminal.read_with(cx, |terminal, cx| {
        let content = terminal.terminal().read(cx).last_content();
        let link = content.last_hovered_word.as_ref();
        link.map(|link| link.word.clone())
    })
}

fn editor_file(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> Option<String> {
    dashboard.read_with(cx, |dashboard, _| {
        dashboard.files.editor_file(TASK).map(str::to_owned)
    })
}

#[gpui::test]
fn a_click_with_the_key_opens_the_file_at_its_line(cx: &mut TestAppContext) {
    let (terminal, dashboard, cx) = open("at src/cart.ts:2:5 end", cx);
    let at = cell(&terminal, 6, cx);
    // Without the key a path is text.
    click(at, Modifiers::default(), cx);
    assert_eq!(underlined(&terminal, cx), None);
    assert_eq!(editor_file(&dashboard, cx), None);

    hover(at, cx);
    let word = underlined(&terminal, cx);
    assert_eq!(word.as_deref(), Some("src/cart.ts:2:5"));
    // Go to File gets the list that was read.
    let kept = dashboard.read_with(cx, |dashboard, _| dashboard.files.file_list(TASK));
    assert!(kept.is_some());

    click(at, held(), cx);
    assert_eq!(editor_file(&dashboard, cx).as_deref(), Some("src/cart.ts"));
    let line = dashboard.update(cx, |dashboard, _| {
        dashboard.take_match_request(TASK, "src/cart.ts")
    });
    assert_eq!(line, Some((2, Some(5), None)));
    assert_eq!(cx.opened_url(), None, "it went to the system");
}

/// Regression: the editor took the place of the terminal, so the release of the key reached no
/// listener, and the path was still underlined when the terminal showed again.
#[gpui::test]
fn the_underline_goes_when_the_terminal_loses_the_focus(cx: &mut TestAppContext) {
    let (terminal, _dashboard, cx) = open("at src/cart.ts:2:5 end", cx);
    let at = cell(&terminal, 6, cx);
    let path = Some("src/cart.ts:2:5".to_owned());
    hover(at, cx);
    click(at, held(), cx);
    assert_eq!(underlined(&terminal, cx), path);
    // No pointer and no key event comes from here on.
    cx.update(|window, cx| window.blur(cx));
    settle(cx);
    assert_eq!(underlined(&terminal, cx), None, "the focus left");

    hover(at, cx);
    assert_eq!(underlined(&terminal, cx), path, "a new hold of the key");
    click(at, held(), cx);
    cx.deactivate_window();
    settle(cx);
    assert_eq!(underlined(&terminal, cx), None, "the window went back");
}

#[gpui::test]
fn a_path_out_of_the_worktree_opens_nothing(cx: &mut TestAppContext) {
    let (terminal, dashboard, cx) = open("../src/cart.ts:2 /etc/hosts:1 src/gone.ts:3", cx);
    for column in [6, 20, 34] {
        let at = cell(&terminal, column, cx);
        hover(at, cx);
        assert_eq!(underlined(&terminal, cx), None, "{column}");
        click(at, held(), cx);
        assert_eq!(editor_file(&dashboard, cx), None, "{column}");
    }
    assert_eq!(cx.opened_url(), None);
}

/// T-0519 M60: the key went down or up with the pointer at rest, and the link followed only once
/// the pointer moved. In the app's root view, which passes the key on.
#[gpui::test]
fn the_link_shows_and_goes_with_the_key_while_the_pointer_rests(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root(cx);
    dashboard.update(cx, |dashboard, cx| dashboard.open("T-0146", cx));
    settle(cx);
    let terminal = cx.update(|_, cx| TerminalCache::cached("T-0146/1", cx));
    let terminal = terminal.expect("Terminal 1 shows");
    let screen = terminal.read_with(cx, |terminal, _| terminal.terminal().clone());
    screen.update(cx, |screen, cx| {
        screen.write_output(b"\x1b[2J\x1b[Hat https://example.com/a end", cx)
    });
    // The key works also while another view has the focus.
    let elsewhere = root.read_with(cx, |root, cx| root.focus_handle(cx));
    cx.update(|window, cx| window.focus(&elsewhere, cx));
    settle(cx);
    let at = cell(&terminal, 6, cx);
    cx.simulate_mouse_move(at, None, Modifiers::default());
    settle(cx);
    assert_eq!(underlined(&terminal, cx), None);

    cx.simulate_modifiers_change(held());
    settle(cx);
    let link = underlined(&terminal, cx);
    assert_eq!(link.as_deref(), Some("https://example.com/a"));

    cx.simulate_modifiers_change(Modifiers::default());
    settle(cx);
    assert_eq!(underlined(&terminal, cx), None);
}
