//! The Font size row of Settings > Editor > Font (T-0445): the size field with − and +, as the
//! terminal's Font size row (`settings_font.rs`). The field applies on Enter or when it loses
//! focus, so the open editors do not lay out again on each key.

use gpui::{Entity, FocusHandle, Focusable, KeyDownEvent, Subscription};
use ui::{Tooltip, prelude::*};

use super::dashboard::Dashboard;
use super::editor_font::EditorFont;
use super::settings_rules::font_size_step;
use super::settings_view::SettingsView;
use crate::components::form::{SettingsInput, text_editor};
use crate::terminals::terminal_font::{SIZE_REASON, size_ok};
use crate::text_view::text_box::{TextBox, TextEvent};

pub struct EditorSizeRow {
    dashboard: Entity<Dashboard>,
    pub size: TextBox,
    smaller: FocusHandle,
    bigger: FocusHandle,
    _typing: Subscription,
}

impl EditorSizeRow {
    pub fn new(
        dashboard: Entity<Dashboard>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) -> Self {
        let saved = saved(&dashboard, cx).size;
        let size = text_editor(&saved.to_string(), None, window, cx);
        size.set_text(saved.to_string(), window, cx);
        let typing = size.subscribe(cx, |view, _, event, cx| match event {
            TextEvent::Edited => cx.notify(),
            TextEvent::Blurred => view.editor_size.apply(cx),
            TextEvent::GoToDefinition(_) | TextEvent::HoverLookup(_) => {}
        });
        Self {
            dashboard,
            size,
            smaller: cx.focus_handle(),
            bigger: cx.focus_handle(),
            _typing: typing,
        }
    }

    /// The field shows the saved size again: the view lives as long as the window, and the size
    /// may be newer than the field.
    pub fn show_saved(&self, window: &mut Window, cx: &mut Context<SettingsView>) {
        let saved = saved(&self.dashboard, cx).size;
        self.size.set_text(saved.to_string(), window, cx);
    }

    fn typed(&self, cx: &App) -> Option<f32> {
        size_ok(&self.size.text(cx), saved(&self.dashboard, cx).size)
    }

    /// Saves the typed size, unless it is wrong or did not change.
    pub fn apply(&self, cx: &mut Context<SettingsView>) {
        let font = saved(&self.dashboard, cx);
        match self.typed(cx) {
            Some(size) if size != font.size => self.dashboard.update(cx, |dashboard, cx| {
                dashboard.set_editor_font(EditorFont { size, ..font }, cx)
            }),
            Some(_) => {}
            // The row shows why.
            None => cx.notify(),
        }
    }

    fn step(&self, delta: f32, window: &mut Window, cx: &mut Context<SettingsView>) {
        let saved = saved(&self.dashboard, cx).size;
        let next = font_size_step(&self.size.text(cx), Some(saved), delta);
        self.size.set_text(next.to_string(), window, cx);
        self.apply(cx);
    }

    /// −, the size field and +.
    pub fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        vec![
            self.smaller.clone(),
            self.size.focus_handle(cx),
            self.bigger.clone(),
        ]
    }

    /// Why the typed size is wrong, for the row's error line.
    pub fn error(&self, cx: &App) -> Option<&'static str> {
        self.typed(cx).is_none().then_some(SIZE_REASON)
    }

    /// − field +.
    pub fn control(&self, cx: &mut Context<SettingsView>) -> AnyElement {
        let invalid = self.typed(cx).is_none();
        let button = |id: &'static str, icon: IconName, tip: &'static str, focus: &FocusHandle| {
            IconButton::new(id, icon)
                .icon_size(IconSize::Small)
                .style(ButtonStyle::Outlined)
                .tooltip(Tooltip::text(tip))
                .track_focus(focus)
        };
        let smaller = button(
            "settings-editor-font-smaller",
            IconName::Dash,
            "Smaller",
            &self.smaller,
        )
        .on_click(cx.listener(|view, _, window, cx| view.editor_size.step(-1., window, cx)));
        let bigger = button(
            "settings-editor-font-bigger",
            IconName::Plus,
            "Bigger",
            &self.bigger,
        )
        .on_click(cx.listener(|view, _, window, cx| view.editor_size.step(1., window, cx)));
        h_flex()
            .flex_none()
            .gap(rems_from_px(6.0_f32))
            .child(smaller)
            .child(
                div()
                    .flex_none()
                    .on_key_down(cx.listener(on_enter))
                    .child(SettingsInput::new(&self.size).width(56.).invalid(invalid)),
            )
            .child(bigger)
            .into_any_element()
    }
}

fn saved(dashboard: &Entity<Dashboard>, cx: &App) -> EditorFont {
    dashboard.read(cx).view().editor_font
}

fn on_enter(
    view: &mut SettingsView,
    event: &KeyDownEvent,
    _: &mut Window,
    cx: &mut Context<SettingsView>,
) {
    let keys = &event.keystroke;
    if keys.key == "enter" && !keys.modifiers.modified() {
        view.editor_size.apply(cx);
    }
}
