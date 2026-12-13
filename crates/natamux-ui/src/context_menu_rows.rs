//! How the rows of a `ContextMenu` look and what the pointer does on them, and the submenu
//! beside its row. Sizes and colours come from `context_menu_look.rs` (T-0430, mockup A).

use gpui::{
    AbsoluteLength, Anchor, AnyElement, App, Context, DefiniteLength, DismissEvent, Div, Entity,
    InteractiveElement, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Role, SharedString, StatefulInteractiveElement, Styled, Window,
    anchored, canvas, div, prelude::FluentBuilder, px,
};

use super::look::{self, Tones};
use super::{BoxCell, ContextMenu, ContextMenuEntry, Handler, Row, SAFETY_ZONE};
use crate::color::Color;
use crate::icon::{Icon, IconPosition, IconSize};
use crate::icon_name::IconName;
use crate::label::{Label, LabelCommon};
use crate::list_item::ListItem;
use crate::shortcut_hint::KeyBinding;
use crate::spacing::h_flex;
use crate::traits::{Disableable, Toggleable};

/// A pointer that moves over a submenu's row puts the guard this far left of itself.
const GUARD_BACK: Pixels = px(100.);

/// An empty box over its parent that writes the parent's bounds to `cell` when drawn, if `on`.
pub(super) fn record_box(cell: BoxCell, on: bool) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            if on {
                cell.set(Some(bounds));
            }
        },
        |_, _, _, _| {},
    )
    .size_full()
    .absolute()
    .top_0()
    .left_0()
}

impl ContextMenuEntry {
    fn tones(&self, lit: bool, on_accent: Color) -> Tones {
        look::entry_tones(
            self.disabled,
            self.toggle.is_some(),
            self.icon_color,
            lit,
            on_accent,
        )
    }

    /// The icon beside the label, if the entry has one.
    fn side_icon(&self, tint: Color) -> Option<Icon> {
        let icon = match &self.custom_icon_path {
            Some(path) => Icon::from_path(path.clone()),
            None => Icon::new(self.icon?),
        };
        Some(icon.size(IconSize::Medium).color(tint))
    }

    fn has_icon(&self) -> bool {
        self.icon.is_some() || self.custom_icon_path.is_some()
    }

    /// The check mark; it keeps its room when the entry is not checked.
    fn check_mark(&self, tint: Color, checked: bool) -> Div {
        let icon = Icon::new(IconName::Check)
            .size(IconSize::Medium)
            .color(tint);
        div()
            .flex_none()
            .child(icon)
            .when(!checked, |mark| mark.invisible())
    }
}

impl ContextMenu {
    /// A full-width row 30 px high whose lit colour is the accent fill.
    fn list_item(&self, ix: usize, cx: &App) -> ListItem {
        let (fill, _) = look::lit_colors(cx);
        ListItem::new(ix)
            .spacing(self.spacing)
            .height(DefiniteLength::from(AbsoluteLength::from(
                look::row_height(),
            )))
            .selected_fill(fill)
    }

    /// Lit: picked by a key, or under the pointer.
    fn lit(&self, ix: usize) -> bool {
        self.selected == Some(ix) || self.hovered == Some(ix)
    }

    fn hover_row(&mut self, ix: usize, on: bool, cx: &mut Context<Self>) {
        let picked = look::pick_after_hover(self.selected, on);
        if picked != self.selected {
            self.selected = picked;
            cx.notify();
        }
        let now = look::next_hovered(self.hovered, ix, on);
        if now != self.hovered {
            self.hovered = now;
            cx.notify();
        }
    }

    /// Whether any entry shows an icon, so text rows line up with the labels.
    fn has_icons(&self) -> bool {
        self.rows.iter().any(|row| match row {
            Row::Entry(entry) => entry.has_icon(),
            _ => false,
        })
    }

    /// Runs `run`, then closes the menu (and a parent with it).
    fn click_handler(
        &self,
        run: Handler,
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + use<> {
        let context = self.action_context.clone();
        let this = cx.weak_entity();
        move |_, window, cx| {
            run(context.as_ref(), window, cx);
            this.update(cx, |menu, cx| {
                menu.picked = true;
                cx.emit(DismissEvent);
            })
            .ok();
        }
    }

    pub(super) fn render_row(
        &self,
        ix: usize,
        row: &Row,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match row {
            Row::Line => look::separator(cx),
            Row::Heading(title) => look::heading(title.clone()),
            Row::Text(text) => look::text_row(text.clone(), self.has_icons()),
            Row::Entry(entry) => self.render_entry(ix, entry, window, cx),
            Row::Custom {
                draw,
                run,
                pickable,
            } => {
                let pickable = *pickable;
                let lit = self.lit(ix);
                let on_click = self.click_handler(run.clone(), cx);
                // A custom row draws its own colours, so it keeps the grey lit colour: its text
                // would not read on the accent fill.
                let item = ListItem::new(ix)
                    .spacing(self.spacing)
                    .toggle_state(lit)
                    .selectable(pickable)
                    .when(pickable, |item| {
                        item.aria_role(Role::MenuItem).on_click(on_click)
                    })
                    .when(pickable && self.selected == Some(ix), |item| {
                        item.aria_active_descendant()
                    })
                    // At least as high as an entry; a row of more lines grows.
                    .child(
                        h_flex()
                            .w_full()
                            .min_h(look::row_height())
                            .px(look::extra_side())
                            .child(draw(window, cx)),
                    );
                div()
                    .id(("menu-row", ix))
                    .when(pickable, |row| {
                        row.on_hover(
                            cx.listener(move |this, on: &bool, _, cx| this.hover_row(ix, *on, cx)),
                        )
                    })
                    .child(item)
                    .into_any_element()
            }
            Row::Opener { label, icon, .. } => {
                self.render_opener(ix, label.clone(), icon.clone(), cx)
            }
        }
    }

    fn render_entry(
        &self,
        ix: usize,
        entry: &ContextMenuEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lit = self.lit(ix);
        let picked = self.selected == Some(ix);
        let off = entry.disabled;
        let (_, on_accent) = look::lit_colors(cx);
        let tones = entry.tones(lit, on_accent);
        let keys = entry
            .action
            .as_deref()
            .and_then(|action| self.keys_of(action, window));
        let shortcut = keys.as_ref().map(KeyBinding::text);

        let text = Label::new(entry.label.clone())
            .size(look::label_size())
            .color(tones.label)
            .truncate();
        let icon = entry.side_icon(tones.icon);
        let has_icon = entry.has_icon();
        let before =
            entry.icon_position == IconPosition::Start && (entry.toggle.is_none() || has_icon);
        let after = entry.icon_position == IconPosition::End;
        let (check_start, check_end) = match entry.toggle {
            Some((side, checked)) => {
                let mark = entry.check_mark(tones.icon, checked);
                match look::mark_side(side, has_icon) {
                    IconPosition::Start => (Some(mark), None),
                    IconPosition::End => (None, Some(mark)),
                }
            }
            None => (None, None),
        };
        let line = h_flex()
            .w_full()
            .px(look::extra_side())
            .gap(look::icon_gap())
            .children(check_start)
            .when_some(icon.clone().filter(|_| before), |line, icon| {
                line.child(icon)
            })
            .child(h_flex().flex_1().min_w_0().child(text))
            .when_some(icon.filter(|_| after), |line, icon| line.child(icon))
            .children(check_end)
            .debug_selector(|| format!("MENU_ITEM-{}", entry.label))
            .children(keys.map(|keys| {
                let keys = keys.size(look::key_size()).disabled(off).color(tones.keys);
                div().ml(look::key_gap()).child(keys)
            }));

        let role = if entry.toggle.is_some() {
            Role::MenuItemCheckBox
        } else {
            Role::MenuItem
        };
        let on_click = self.click_handler(entry.handler.clone(), cx);
        let item = self
            .list_item(ix, cx)
            .disabled(off)
            .toggle_state(lit)
            .aria_role(role)
            .aria_label(entry.label.clone())
            .when(picked, |item| item.aria_active_descendant())
            .when_some(entry.toggle, |item, (_, checked)| {
                item.aria_checked(checked)
            })
            .when_some(shortcut, |item, shortcut| item.aria_keyshortcuts(shortcut))
            .map(|item| self.with_entry_hover(item, ix, off, cx))
            .child(line)
            .on_click(on_click);
        div()
            .id(("menu-row", ix))
            .when(!off, |row| {
                row.on_hover(cx.listener(move |this, on: &bool, _, cx| this.hover_row(ix, *on, cx)))
            })
            .child(item)
            .into_any_element()
    }

    /// The hover rule of an entry: in a submenu it tells the parent where the pointer is; in a
    /// top menu an entry that is on takes the focus and closes another row's submenu.
    fn with_entry_hover(
        &self,
        item: ListItem,
        ix: usize,
        off: bool,
        cx: &mut Context<Self>,
    ) -> ListItem {
        if self.parent.is_some() {
            item.on_hover(cx.listener(Self::on_submenu_entry_hover))
        } else if off {
            item
        } else {
            item.on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if !*hovered {
                    return;
                }
                this.forget_pick_and_focus(window, cx);
                if this.side.open.is_some() && !this.side.open_at(ix) {
                    this.close_submenu(cx);
                }
            }))
        }
    }

    fn on_submenu_entry_hover(
        &mut self,
        hovered: &bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entered = *hovered;
        if entered {
            self.selected = None;
            cx.notify();
        }
        let Some(parent) = self.parent.clone() else {
            return;
        };
        let pointer_x = window.mouse_position().x;
        parent.update(cx, |parent, cx| {
            if entered {
                parent.selected = None;
                parent.side.pointer_in_sub = true;
                return;
            }
            // Left of the guard the pointer goes back to the parent's rows; across it, on the
            // way to the submenu, it does not.
            let back = parent.side.guard_x.is_none_or(|guard| pointer_x < guard);
            if parent.side.open.is_some() && back {
                parent.close_submenu(cx);
                parent.selected = None;
            }
        });
    }

    fn render_opener(
        &self,
        ix: usize,
        label: SharedString,
        icon: Option<SharedString>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let picked = self.selected == Some(ix);
        let lit = picked || self.side.open_at(ix);
        let (_, on_accent) = look::lit_colors(cx);
        let (label_tone, chevron_tone) = if lit {
            (on_accent, on_accent)
        } else {
            (Color::Default, Color::Muted)
        };
        let icon = icon.map(|path| {
            Icon::from_path(path)
                .size(IconSize::Medium)
                .color(chevron_tone)
        });
        let text = h_flex()
            .w_full()
            .px(look::extra_side())
            .gap(look::icon_gap())
            .justify_between()
            .children(icon)
            .child(
                h_flex().flex_1().min_w_0().child(
                    Label::new(label.clone())
                        .size(look::label_size())
                        .color(label_tone)
                        .truncate(),
                ),
            )
            .child(
                Icon::new(IconName::ChevronRight)
                    .size(IconSize::Small)
                    .color(chevron_tone),
            );
        let item = self
            .list_item(ix, cx)
            .toggle_state(lit)
            .aria_role(Role::MenuItem)
            .aria_label(label)
            .when(picked, |item| item.aria_active_descendant())
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                this.on_opener_hover(ix, *hovered, window, cx)
            }))
            .on_click(
                cx.listener(move |this, _, window, cx| this.open_submenu(ix, false, window, cx)),
            )
            .child(record_box(self.side.opener_box.clone(), lit))
            .child(text);
        div()
            .id(("menu-opener", ix))
            // A press on the row must not close its submenu through the hover end.
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                if event.button == MouseButton::Left {
                    this.side.opener_pressed = true;
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, event: &MouseUpEvent, _, _| {
                if event.button == MouseButton::Left {
                    this.side.opener_pressed = false;
                }
            }))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if this.side.open.is_some() || this.selected == Some(ix) {
                    this.side.guard_x = Some(event.position.x - GUARD_BACK);
                }
                cx.notify();
            }))
            .child(item)
            .into_any_element()
    }

    fn on_opener_hover(
        &mut self,
        ix: usize,
        entered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entered {
            self.forget_pick_and_focus(window, cx);
            self.side.pointer_in_sub = false;
            self.side.guard_x = Some(window.mouse_position().x - SAFETY_ZONE);
            self.open_submenu(ix, false, window, cx);
            cx.notify();
            return;
        }
        if self.side.opener_pressed || !self.side.open_at(ix) || self.side.pointer_in_sub {
            return;
        }
        let pointer = window.mouse_position();
        if self.side.zone().is_some_and(|zone| zone.contains(&pointer)) {
            return;
        }
        self.close_submenu(cx);
        self.forget_pick_and_focus(window, cx);
        cx.notify();
    }

    /// The submenu beside its row: `top` under the menu's top edge, on the right of the menu or,
    /// when `on_left`, on its left.
    pub(super) fn render_submenu(
        &self,
        row: usize,
        submenu: Entity<ContextMenu>,
        top: Pixels,
        on_left: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let corner = if on_left {
            Anchor::TopRight
        } else {
            Anchor::TopLeft
        };
        let zone = div()
            .id(("submenu-zone", row))
            .occlude()
            .child(record_box(self.side.last_box.clone(), true))
            .child(submenu);
        div()
            .id(("submenu-place", row))
            .absolute()
            .top(top)
            .map(|place| {
                if on_left {
                    place.right_full().mr_neg_0p5()
                } else {
                    place.left_full().ml_neg_0p5()
                }
            })
            .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                if *hovered {
                    this.side.pointer_in_sub = true;
                }
            }))
            .child(
                anchored()
                    .anchor(corner)
                    .snap_to_window_with_margin(px(8.))
                    .child(zone),
            )
    }
}
