//! A popup at a point of the window (T-0443): the usages popup and Choose Declaration. Unlike a
//! dialog it has no scrim and sits at the name the caret is on. The layer draws it above the
//! views, moved to stay in the window; a click outside, Esc, a window resize and a focus that
//! left it close it, and focus goes back to the opener.

use gpui::{
    Anchor, AnyView, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Global,
    KeystrokeEvent, MouseButton, MouseDownEvent, Pixels, Point, Size, Subscription, anchored,
    deferred, point,
};
use ui::prelude::*;

use super::menu::MenuLayer;
use crate::text_view::code_jump::NameAnchor;

/// The gap between the popup and the line of the name.
const GAP: f32 = 2.;
/// Room the popup needs under the line: the header and four rows.
const MIN_ROOM: f32 = 36. + 4. * 24. + 8.;

/// Which side of the name's line the popup opens on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Below,
    Above,
}

/// Under the line when the window has room for the header and four rows, else above it.
pub fn side_for(below_y: f32, viewport_height: f32) -> Side {
    if viewport_height - below_y - GAP >= MIN_ROOM {
        Side::Below
    } else {
        Side::Above
    }
}

struct Open {
    view: AnyView,
    focus: FocusHandle,
    at: Point<Pixels>,
    side: Side,
    viewport: Size<Pixels>,
    opener: Option<FocusHandle>,
    /// The focus was inside once: a later loss of it closes the popup.
    seen_focus: bool,
    _dismiss: Subscription,
    _keys: Subscription,
}

pub struct PopupLayer {
    open: Option<Open>,
}

struct GlobalPopupLayer(Entity<PopupLayer>);

impl Global for GlobalPopupLayer {}

impl PopupLayer {
    /// Makes the window's popup layer. The root view renders it as a child.
    pub fn init(cx: &mut App) -> Entity<Self> {
        let layer = cx.new(|_| PopupLayer { open: None });
        cx.set_global(GlobalPopupLayer(layer.clone()));
        layer
    }

    /// Shows `view` under the name at `anchor` (above it when the window has no room under it).
    /// Another popup is replaced. `view` closes itself with `cx.emit(DismissEvent)` and tracks
    /// its focus handle.
    pub fn open<V>(view: Entity<V>, anchor: Option<NameAnchor>, window: &mut Window, cx: &mut App)
    where
        V: Render + Focusable + EventEmitter<DismissEvent>,
    {
        let Some(layer) = cx.try_global::<GlobalPopupLayer>().map(|g| g.0.clone()) else {
            return;
        };
        layer.update(cx, |layer, cx| layer.show(view, anchor, window, cx));
    }

    /// A popup shows, for the flow tests.
    #[cfg(test)]
    pub fn is_open(cx: &App) -> bool {
        cx.try_global::<GlobalPopupLayer>()
            .is_some_and(|global| global.0.read(cx).open.is_some())
    }

    /// The open popup, for the flow tests.
    #[cfg(test)]
    pub fn top_view(cx: &App) -> Option<AnyView> {
        let layer = cx.try_global::<GlobalPopupLayer>()?;
        layer.0.read(cx).open.as_ref().map(|open| open.view.clone())
    }

    fn show<V>(
        &mut self,
        view: Entity<V>,
        anchor: Option<NameAnchor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) where
        V: Render + Focusable + EventEmitter<DismissEvent>,
    {
        let viewport = window.viewport_size();
        // Without an anchor the popup sits in the upper left third, as the first screen of text.
        let anchor = anchor.unwrap_or_else(|| {
            let spot = point(viewport.width / 3., viewport.height / 4.);
            NameAnchor {
                below: spot,
                above: spot,
            }
        });
        let side = side_for(f32::from(anchor.below.y), f32::from(viewport.height));
        let at = match side {
            Side::Below => point(anchor.below.x, anchor.below.y + px(GAP)),
            Side::Above => point(anchor.above.x, anchor.above.y - px(GAP)),
        };
        // A second popup over the first keeps the first one's opener. From a menu item (Labels…)
        // focus goes back to where the menu came from, not to the menu that is gone by then.
        let opener = match self.open.take() {
            Some(open) => open.opener,
            None => MenuLayer::opener(cx).or_else(|| window.focused(cx)),
        };
        let dismiss = cx.subscribe_in(&view, window, |layer, _, _: &DismissEvent, window, cx| {
            layer.hide(true, window, cx);
        });
        let focus = view.read(cx).focus_handle(cx);
        let layer = cx.weak_entity();
        let esc = focus.clone();
        let keys = cx.intercept_keystrokes(move |event: &KeystrokeEvent, window, cx| {
            let keys = &event.keystroke;
            if keys.key != "escape" || keys.modifiers.modified() {
                return;
            }
            if !esc.contains_focused(window, cx) {
                return;
            }
            cx.stop_propagation();
            let layer = layer.clone();
            // Closing drops this listener, so it waits until the key is handled.
            window.defer(cx, move |window, cx| {
                layer
                    .update(cx, |layer, cx| layer.hide(true, window, cx))
                    .ok();
            });
        });
        window.focus(&focus, cx);
        self.open = Some(Open {
            view: view.into(),
            focus,
            at,
            side,
            viewport,
            opener,
            seen_focus: false,
            _dismiss: dismiss,
            _keys: keys,
        });
        cx.notify();
    }

    fn on_outside_click(
        &mut self,
        _: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hide(true, window, cx);
    }

    /// Closes the popup; `refocus` gives the focus back to the opener.
    fn hide(&mut self, refocus: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else {
            return;
        };
        if let Some(opener) = open.opener.filter(|_| refocus) {
            window.focus(&opener, cx);
        }
        cx.notify();
    }
}

impl Render for PopupLayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport = window.viewport_size();
        let Some(open) = self.open.as_mut() else {
            return div().into_any_element();
        };
        let inside = open.focus.contains_focused(window, cx);
        open.seen_focus |= inside;
        // A resize closes it, and so does focus that moved away (another tab, task or click).
        if open.viewport != viewport || (open.seen_focus && !inside) {
            let refocus = open.viewport != viewport;
            cx.defer_in(window, move |layer, window, cx| {
                layer.hide(refocus, window, cx)
            });
            return div().into_any_element();
        }
        let anchor = match open.side {
            Side::Below => Anchor::TopLeft,
            Side::Above => Anchor::BottomLeft,
        };
        let backdrop = div()
            .id("popup-backdrop")
            .w(viewport.width)
            .h(viewport.height)
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_outside_click))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_outside_click));
        let panel = div()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(open.view.clone());
        div()
            .child(
                deferred(anchored().position(point(px(0.), px(0.))).child(backdrop))
                    .with_priority(3),
            )
            .child(
                deferred(
                    anchored()
                        .position(open.at)
                        .anchor(anchor)
                        .snap_to_window_with_margin(px(8.))
                        .child(panel),
                )
                .with_priority(4),
            )
            .into_any_element()
    }
}

#[cfg(test)]
#[path = "popup_layer_tests.rs"]
mod tests;
