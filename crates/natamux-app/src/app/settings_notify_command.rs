//! The "Run a command when a task needs you" row of Settings > General: the command field, which
//! applies on Enter or when it loses focus, and Test, which runs what is typed
//! (`app/notify_command.rs`).

use gpui::{ClickEvent, Entity, FocusHandle, Focusable, KeyDownEvent, Subscription};
use ui::{Tooltip, prelude::*};

use super::dashboard::Dashboard;
use super::notify_command;
use super::settings_view::SettingsView;
use crate::components::button_style::{action_button, busy};
use crate::components::form::{SettingsInput, text_editor};
use crate::components::toast_rules::ToastTone;
use crate::components::toasts::push_toast;
use crate::text_view::text_box::{TextBox, TextEvent};

/// Fits beside Test in the smallest window.
const FIELD_WIDTH: f32 = 340.;
const STRICT_REASON: &str = "Off in Strict mode, which keeps task data on this machine";
const UNREAD_REASON: &str = "Off until the security settings are read";

pub struct NotifyCommandRow {
    dashboard: Entity<Dashboard>,
    pub field: TextBox,
    test_focus: FocusHandle,
    testing: bool,
    _typing: Subscription,
}

impl NotifyCommandRow {
    pub fn new(
        dashboard: Entity<Dashboard>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) -> Self {
        let field = text_editor("~/bin/needs-me.sh", None, window, cx);
        let typing = field.subscribe(cx, |view, _, event, cx| match event {
            TextEvent::Edited => cx.notify(),
            TextEvent::Blurred => view.notify_command.apply(cx),
            TextEvent::GoToDefinition(_) | TextEvent::HoverLookup(_) => {}
        });
        let row = Self {
            dashboard,
            field,
            test_focus: cx.focus_handle(),
            testing: false,
            _typing: typing,
        };
        row.show_saved(window, cx);
        row
    }

    pub fn show_saved(&self, window: &mut Window, cx: &mut App) {
        let saved = self.dashboard.read(cx).view().notify_command.clone();
        self.field.set_text(saved, window, cx);
    }

    /// The typed command, when it may run.
    fn typed(&self, cx: &App) -> Option<String> {
        let off = self.dashboard.read(cx).notify_command_off();
        notify_command::active(&self.field.text(cx), off)
    }

    /// Saves the typed command when it changed.
    pub fn apply(&self, cx: &mut Context<SettingsView>) {
        let command = self.field.text(cx).trim().to_owned();
        if command != self.dashboard.read(cx).view().notify_command {
            self.dashboard.update(cx, |dashboard, cx| {
                dashboard.set_notify_command(command, cx)
            });
        }
    }

    fn test(&mut self, cx: &mut Context<SettingsView>) {
        self.apply(cx);
        let Some(command) = self.typed(cx).filter(|_| !self.testing) else {
            return;
        };
        self.testing = true;
        let answer = notify_command::start(command, vec![notify_command::test_event()]);
        cx.spawn(async move |view, cx| {
            let ran = answer
                .await
                .unwrap_or_else(|_| Err("did not start".to_owned()));
            view.update(cx, |view, cx| view.notify_command.tested(ran, cx))
                .ok();
        })
        .detach();
        cx.notify();
    }

    fn tested(&mut self, ran: Result<(), String>, cx: &mut Context<SettingsView>) {
        self.testing = false;
        let (text, tone, detail) = match ran {
            Ok(()) => ("The command ran.", ToastTone::Success, None),
            Err(reason) => ("The command failed.", ToastTone::Error, Some(reason)),
        };
        push_toast(text, tone, detail, Vec::new(), cx);
        cx.notify();
    }

    /// The field and Test.
    pub fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        vec![self.field.focus_handle(cx), self.test_focus.clone()]
    }

    /// Why the command does not run, for the row's error line.
    pub fn error(&self, cx: &App) -> Option<&'static str> {
        let data = &self.dashboard.read(cx).data;
        if data.security.strict {
            return Some(STRICT_REASON);
        }
        (!data.security_read).then_some(UNREAD_REASON)
    }

    pub fn control(&self, cx: &mut Context<SettingsView>) -> AnyElement {
        let test = action_button("settings-notify-command-test", "Test")
            .disabled(self.typed(cx).is_none())
            .tooltip(Tooltip::text("Run the command now with a made-up task."))
            .track_focus(&self.test_focus)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.notify_command.test(cx)));
        h_flex()
            .flex_none()
            .gap(rems_from_px(6.0_f32))
            .child(
                div()
                    .flex_none()
                    .on_key_down(cx.listener(on_enter))
                    .child(SettingsInput::new(&self.field).width(FIELD_WIDTH)),
            )
            .child(busy(test, self.testing))
            .into_any_element()
    }
}

fn on_enter(
    view: &mut SettingsView,
    event: &KeyDownEvent,
    _: &mut Window,
    cx: &mut Context<SettingsView>,
) {
    let keys = &event.keystroke;
    if keys.key == "enter" && !keys.modifiers.modified() {
        view.notify_command.apply(cx);
    }
}

#[cfg(test)]
#[path = "settings_notify_command_tests.rs"]
mod tests;
