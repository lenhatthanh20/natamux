//! Real platform input for the flows (A0.11): a click, a pointer move and a held key, sent through
//! the window's own dispatch. Split from `flow_bench_steps.rs` to keep that file small.

use anyhow::{Result, anyhow};
use gpui::{AsyncApp, Keystroke, MouseButton, Pixels, PlatformInput, Point, WindowHandle};

use super::super::in_window;
use crate::app::shots_input;
use crate::app::window::Root;

/// A real left click at `position` of the window: a move, a press and a release, sent through
/// the window's own dispatch as the platform's input is (A0.11). Root is not leased.
pub(super) fn click(
    handle: WindowHandle<Root>,
    position: Point<Pixels>,
    cx: &mut AsyncApp,
) -> Result<()> {
    send(handle, shots_input::click(MouseButton::Left, position), cx)
}

/// A real pointer move to `position`, with no button down.
pub(super) fn hover(
    handle: WindowHandle<Root>,
    position: Point<Pixels>,
    cx: &mut AsyncApp,
) -> Result<()> {
    send(handle, vec![shots_input::pointer_to(position)], cx)
}

/// `key` (such as `down` or `ctrl-f`) pressed `count` times in a row at the focused element, with
/// no wait between the presses, as a held key repeats.
#[allow(dead_code)] // The list and editor flows of the other part use it.
pub(super) fn hold_key(
    handle: WindowHandle<Root>,
    key: &str,
    count: usize,
    cx: &mut AsyncApp,
) -> Result<()> {
    let keystroke = Keystroke::parse(key).map_err(|error| anyhow!("{error}"))?;
    in_window(handle, cx, |window, cx| {
        for _ in 0..count {
            window.dispatch_keystroke(keystroke.clone(), cx);
        }
    })
}

fn send(handle: WindowHandle<Root>, events: Vec<PlatformInput>, cx: &mut AsyncApp) -> Result<()> {
    in_window(handle, cx, |window, cx| {
        for event in events {
            window.dispatch_event(event, cx);
        }
    })
}
