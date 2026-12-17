//! How the Phone page draws: the alerts, then Phone page, Pair a phone, Paired phones and
//! Set up.

use gpui::{ClickEvent, KeyDownEvent, Rems};
use ui::{Switch, Tooltip, prelude::*};

use super::super::super::clock::now_ms;
use super::super::super::phone_rules::{
    StatusTone, address_text, device_help, ends_text, hosts_text, one_line, serve_command,
    status_line, switch_on,
};
use super::{PhoneRows, SettingsView, copy, is_enter};
use crate::components::button_style::{action_button, button_icon, quiet_button};
use crate::components::form::SettingsInput;
use crate::components::settings_card::{
    SeparatorInset, SettingsCard, SettingsGroup, SettingsRow, foot_text,
};
use crate::components::settings_tile::{AlertKind, SettingsAlert};
use crate::text_view::text_box::TextBox;

const SWITCH_HELP: &str = "Serves a small web page on 127.0.0.1 for your phone.";
const PORT_HELP: &str = "The port of that page on this computer.";
const HOSTS_HELP: &str = "The names the phone may use, split by commas or spaces.";
const PAIR_HELP: &str = "A one-use code the phone types to sign in.";
const SETUP_LINE: &str = "Give the phone an HTTPS address with Tailscale, then pair:";
const STRICT_TEXT: &str = "Strict mode keeps task data on the Mac, so the phone page cannot run.";
const OFF_TIP: &str = "Turn the phone page on first";
const FIELD_WIDTH: f32 = 220.;

fn code_size() -> Rems {
    rems_from_px(20.0_f32)
}

impl PhoneRows {
    /// The page body, to sit in the scroll area under the header.
    pub fn content(&mut self, window: &mut Window, cx: &mut Context<SettingsView>) -> AnyElement {
        if !self.open {
            self.open = true;
            self.refresh(cx);
        }
        // Turning Strict on stops the listener: the state is read again.
        let strict = self.strict(cx);
        if self.strict_seen.is_some_and(|seen| seen != strict) {
            self.refresh(cx);
        }
        self.strict_seen = Some(strict);
        self.fill_fields(window, cx);
        while self.revoke_stops.len() < self.devices.len() {
            self.revoke_stops.push(cx.focus_handle());
        }
        let strict_alert = strict.then(|| {
            SettingsAlert::new(AlertKind::Warning, "Off in Strict mode").text(STRICT_TEXT)
        });
        let read_alert = self.problem.clone().map(|text| {
            let retry = action_button("phone-retry", "Retry")
                .track_focus(&self.retry_focus)
                .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.phone.refresh(cx)));
            SettingsAlert::new(AlertKind::Warning, "Could not read the phone settings")
                .text(text)
                .action(retry)
        });
        let locked = self.locked(cx);
        v_flex()
            .w_full()
            .children(strict_alert)
            .children(read_alert)
            .child(self.page_group(strict, locked, cx))
            .child(self.pair_group(locked, cx))
            .child(self.devices_group(cx))
            .child(self.setup_group(cx))
            .into_any_element()
    }

    fn page_group(
        &self,
        strict: bool,
        locked: bool,
        cx: &mut Context<SettingsView>,
    ) -> SettingsGroup {
        let status = self.status.as_ref().map(|status| {
            let (text, tone) = status_line(status, strict);
            let color = match tone {
                StatusTone::Running => Color::Success,
                StatusTone::Off => Color::Muted,
                StatusTone::NotRunning => Color::Warning,
            };
            Label::new(text).size(LabelSize::Small).color(color)
        });
        let help = v_flex().child(foot_text(SWITCH_HELP)).children(status);
        let on = self
            .status
            .as_ref()
            .is_some_and(|status| switch_on(status, strict));
        let switch = div()
            .id("settings-phone-stop")
            .when(!locked, |stop| stop.track_focus(&self.switch_focus))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                let keys = &event.keystroke;
                if matches!(keys.key.as_str(), "space" | "enter") && !keys.modifiers.modified() {
                    cx.stop_propagation();
                    view.phone.flip(cx);
                }
            }))
            .child(
                Switch::new("settings-phone", on.into())
                    .disabled(locked)
                    .on_click(cx.listener(|view, _, _, cx| view.phone.flip(cx))),
            );
        let saved_hosts = self
            .status
            .as_ref()
            .map(|status| hosts_text(&status.hosts))
            .unwrap_or_default();
        let saved_port = self
            .status
            .as_ref()
            .map(|status| status.port.to_string())
            .unwrap_or_default();
        let port = field(&self.port, saved_port, self.port_error.is_some(), locked).on_key_down(
            cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if is_enter(event) {
                    view.phone.apply_port(cx);
                }
            }),
        );
        let hosts = field(&self.hosts, saved_hosts, self.hosts_error.is_some(), locked)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if is_enter(event) {
                    view.phone.apply_hosts(cx);
                }
            }));
        let card = SettingsCard::new(SeparatorInset::Text)
            .child(
                SettingsRow::new("settings-row-phone", "Phone page")
                    .help_child(help)
                    .disabled(locked)
                    .control(switch),
            )
            .child(
                SettingsRow::new("settings-row-phone-port", "Port")
                    .help(PORT_HELP)
                    .error(self.port_error.clone())
                    .disabled(locked)
                    .control(port),
            )
            .child(
                SettingsRow::new("settings-row-phone-hosts", "Allowed host names")
                    .help(HOSTS_HELP)
                    .error(self.hosts_error.clone())
                    .disabled(locked)
                    .control(hosts),
            );
        SettingsGroup::new("Phone page").child(card)
    }

    fn pair_group(&self, locked: bool, cx: &mut Context<SettingsView>) -> SettingsGroup {
        let on = self.status.as_ref().is_some_and(|status| status.on);
        let pair = action_button("phone-pair", "Pair phone")
            .disabled(locked || !on)
            .when(!locked, |button| button.track_focus(&self.pair_focus))
            .when(!on, |button| button.tooltip(Tooltip::text(OFF_TIP)))
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.phone.pair(cx)));
        let mut card = SettingsCard::new(SeparatorInset::Text).child(
            SettingsRow::new("settings-row-phone-pair", "Pair phone")
                .help(PAIR_HELP)
                .disabled(locked || !on)
                .control(pair),
        );
        if let Some(shown) = self.code.as_ref().filter(|_| !locked) {
            let hosts = self
                .status
                .as_ref()
                .map(|status| status.hosts.clone())
                .unwrap_or_default();
            let code = shown.pairing.code.clone();
            let label = Label::new(code.clone())
                .size(LabelSize::Custom(code_size()))
                .weight(gpui::FontWeight::SEMIBOLD)
                .buffer_font(cx);
            let copy_code = action_button("phone-copy-code", "Copy")
                .start_icon(button_icon("copy"))
                .track_focus(&self.copy_code_focus)
                .on_click(move |_: &ClickEvent, _, cx| copy(code.clone(), "Copied the code.", cx));
            card = card.child(
                SettingsRow::new("settings-row-phone-code", address_text(&hosts))
                    .help(ends_text(&shown.pairing.ends_at, now_ms()))
                    .control(label)
                    .control(copy_code),
            );
        }
        SettingsGroup::new("Pair a phone").child(card)
    }

    fn devices_group(&self, cx: &mut Context<SettingsView>) -> SettingsGroup {
        let mut card = SettingsCard::new(SeparatorInset::Text);
        if self.devices.is_empty() {
            card = card.child(
                SettingsRow::new("phone-devices-none", "No phone is paired.")
                    .label_color(Color::Muted),
            );
        }
        let now = now_ms();
        for (index, device) in self.devices.iter().enumerate() {
            let picked = device.clone();
            let mut revoke = quiet_button(("phone-revoke", index), "Revoke").on_click(cx.listener(
                move |view, _: &ClickEvent, window, cx| view.phone.ask_revoke(&picked, window, cx),
            ));
            if let Some(stop) = self.revoke_stops.get(index) {
                revoke = revoke.track_focus(stop);
            }
            card = card.child(
                SettingsRow::new(("phone-device", index), one_line(&device.name))
                    .help(device_help(device, now))
                    .control(revoke),
            );
        }
        SettingsGroup::new("Paired phones")
            .count(self.devices.len().to_string())
            .child(card)
    }

    fn setup_group(&self, cx: &mut Context<SettingsView>) -> SettingsGroup {
        let port = self.status.as_ref().map_or(4318, |status| status.port);
        let command = serve_command(port);
        let line = Label::new(command.clone())
            .size(LabelSize::Small)
            .color(Color::Muted)
            .buffer_font(cx);
        let copy_command = action_button("phone-copy-command", "Copy")
            .start_icon(button_icon("copy"))
            .track_focus(&self.copy_command_focus)
            .on_click(move |_: &ClickEvent, _, cx| {
                copy(command.clone(), "Copied the command.", cx)
            });
        let card = SettingsCard::new(SeparatorInset::Text).child(
            SettingsRow::new("settings-row-phone-setup", SETUP_LINE)
                .help_child(line)
                .control(copy_command),
        );
        SettingsGroup::new("Set up").child(card)
    }
}

/// A text field, or its saved value while the page is locked (no typing then).
fn field(text: &TextBox, saved: String, invalid: bool, locked: bool) -> Div {
    let inner = if locked {
        Label::new(saved)
            .size(LabelSize::Small)
            .color(Color::Muted)
            .into_any_element()
    } else {
        SettingsInput::new(text)
            .width(FIELD_WIDTH)
            .invalid(invalid)
            .into_any_element()
    };
    div().flex_none().child(inner)
}
