//! The Phone page of Settings (T-0474): turn the daemon's phone page on, its port and allowed
//! host names, a pairing code, the paired phones, and the `tailscale serve` line. The daemon has
//! no mobile event: the page reads `GET /mobile` and `GET /mobile/devices` when it shows, when
//! the window becomes active, after each action, and every 3 s while a code shows.

use std::collections::BTreeSet;
use std::time::Duration;

use gpui::{ClipboardItem, Entity, FocusHandle, Focusable, KeyDownEvent, Subscription, Task};
use natamux_client::ClientError;
use natamux_proto::projects::mobile::{MobileDevice, MobileDevices, MobilePairing, MobileStatus};
use serde_json::{Value, json};
use ui::prelude::*;

use super::super::clock::now_ms;
use super::super::dashboard::Dashboard;
use super::super::phone_rules::{
    code_still_shown, hosts_text, new_devices, one_line, parse_port, poll_goes_on, read_problem,
    split_hosts, switch_on,
};
use super::super::source::reason;
use super::SettingsView;
use crate::components::confirm::Confirm;
use crate::components::form::text_editor;
use crate::components::toast_rules::ToastTone;
use crate::components::toasts::toast;
use crate::text_view::text_box::{TextBox, TextEvent};

/// How often the device list is read while a code shows.
const POLL: Duration = Duration::from_secs(3);

/// The field a save came from: where its error shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Switch,
    Port,
    Hosts,
}

/// A pairing code on screen, with the phones paired when it was made.
struct ShownCode {
    pairing: MobilePairing,
    at_start: BTreeSet<String>,
}

pub struct PhoneRows {
    dashboard: Entity<Dashboard>,
    status: Option<MobileStatus>,
    devices: Vec<MobileDevice>,
    /// Why the last read failed; the controls are off while it shows.
    problem: Option<String>,
    reading: bool,
    /// A read was asked for while one ran.
    again: bool,
    /// The page is on screen: it was read since it showed.
    open: bool,
    strict_seen: Option<bool>,
    port: TextBox,
    hosts: TextBox,
    port_error: Option<String>,
    hosts_error: Option<String>,
    /// The values last put in each field: a read does not undo typing, and a blur sends only
    /// what the person changed.
    filled_port: Option<u16>,
    filled_hosts: Option<Vec<String>>,
    code: Option<ShownCode>,
    poll: Option<Task<()>>,
    switch_focus: FocusHandle,
    pair_focus: FocusHandle,
    copy_code_focus: FocusHandle,
    copy_command_focus: FocusHandle,
    retry_focus: FocusHandle,
    /// One stop per Revoke, grown while drawing.
    revoke_stops: Vec<FocusHandle>,
    _typing: [Subscription; 2],
}

impl PhoneRows {
    pub fn new(
        dashboard: Entity<Dashboard>,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) -> Self {
        let port = text_editor("4318", None, window, cx);
        let hosts = text_editor("mac.tail1234.ts.net", None, window, cx);
        let port_typing = port.subscribe(cx, |view, _, event, cx| match event {
            TextEvent::Edited => cx.notify(),
            TextEvent::Blurred => view.phone.apply_port(cx),
            _ => {}
        });
        let hosts_typing = hosts.subscribe(cx, |view, _, event, cx| match event {
            TextEvent::Edited => cx.notify(),
            TextEvent::Blurred => view.phone.apply_hosts(cx),
            _ => {}
        });
        Self {
            dashboard,
            status: None,
            devices: Vec::new(),
            problem: None,
            reading: false,
            again: false,
            open: false,
            strict_seen: None,
            port,
            hosts,
            port_error: None,
            hosts_error: None,
            filled_port: None,
            filled_hosts: None,
            code: None,
            poll: None,
            switch_focus: cx.focus_handle(),
            pair_focus: cx.focus_handle(),
            copy_code_focus: cx.focus_handle(),
            copy_command_focus: cx.focus_handle(),
            retry_focus: cx.focus_handle(),
            revoke_stops: Vec::new(),
            _typing: [port_typing, hosts_typing],
        }
    }

    fn strict(&self, cx: &App) -> bool {
        self.dashboard.read(cx).data.security.strict
    }

    /// The switch, port, hosts and Pair phone are off: Strict mode, or nothing read.
    fn locked(&self, cx: &App) -> bool {
        self.strict(cx) || self.problem.is_some() || self.status.is_none()
    }

    /// The page left the screen: it reads again when it shows. The code and its poll end too,
    /// so nothing reads the devices while the page is not shown.
    pub fn hidden(&mut self) {
        self.open = false;
        self.poll = None;
        self.stop_code();
    }

    /// The window became active: read again while the page shows.
    pub fn activated(&mut self, cx: &mut Context<SettingsView>) {
        let shown = self.dashboard.read(cx).settings == Some(super::SettingsPage::Phone);
        if self.open && shown {
            self.refresh(cx);
        }
    }

    /// Reads the state and the devices.
    pub fn refresh(&mut self, cx: &mut Context<SettingsView>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            self.problem = Some("The app has no daemon to read from.".into());
            cx.notify();
            return;
        };
        if self.reading {
            self.again = true;
            return;
        }
        self.reading = true;
        let (status, devices) = (source.mobile(), source.mobile_devices());
        cx.spawn(async move |view, cx| {
            let (status, devices) = (status.await, devices.await);
            view.update(cx, |view, cx| view.phone.read_done(status, devices, cx))
                .ok();
        })
        .detach();
    }

    fn read_done(
        &mut self,
        status: Result<MobileStatus, ClientError>,
        devices: Result<MobileDevices, ClientError>,
        cx: &mut Context<SettingsView>,
    ) {
        self.reading = false;
        self.problem = None;
        match status {
            Ok(status) => self.status = Some(status),
            Err(error) => self.problem = Some(read_problem(&error)),
        }
        match devices {
            Ok(list) => {
                self.devices = list.devices;
                self.check_code(cx);
            }
            Err(error) => {
                self.problem.get_or_insert_with(|| read_problem(&error));
            }
        }
        if std::mem::take(&mut self.again) {
            self.refresh(cx);
        }
        cx.notify();
    }

    /// Puts the saved port and hosts in a field when they changed, unless it has the focus.
    fn fill_fields(&mut self, window: &mut Window, cx: &mut Context<SettingsView>) {
        let Some(status) = self.status.clone() else {
            return;
        };
        let port_free = !self.port.focus_handle(cx).contains_focused(window, cx);
        if port_free && self.filled_port != Some(status.port) {
            self.port.set_text(status.port.to_string(), window, cx);
            self.filled_port = Some(status.port);
            self.port_error = None;
        }
        let hosts_free = !self.hosts.focus_handle(cx).contains_focused(window, cx);
        if hosts_free && self.filled_hosts.as_ref() != Some(&status.hosts) {
            self.hosts.set_text(hosts_text(&status.hosts), window, cx);
            self.filled_hosts = Some(status.hosts);
            self.hosts_error = None;
        }
    }

    /// `PUT /mobile`; the answer is the new state. A refused port or hosts shows under its field,
    /// a refused switch in a toast.
    fn save(&mut self, body: Value, field: Field, cx: &mut Context<SettingsView>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        let answer = source.save_mobile(body);
        cx.spawn(async move |view, cx| {
            let answer = answer.await;
            view.update(cx, |view, cx| view.phone.saved(field, answer, cx))
                .ok();
        })
        .detach();
    }

    fn saved(
        &mut self,
        field: Field,
        answer: Result<MobileStatus, ClientError>,
        cx: &mut Context<SettingsView>,
    ) {
        let error = match answer {
            Ok(status) => {
                self.status = Some(status);
                None
            }
            Err(error) => Some(reason(&error)),
        };
        match field {
            Field::Port => self.port_error = error,
            Field::Hosts => self.hosts_error = error,
            Field::Switch => {
                if let Some(text) = error {
                    toast(&text, ToastTone::Error, cx);
                }
            }
        }
        self.refresh(cx);
        cx.notify();
    }

    fn flip(&mut self, cx: &mut Context<SettingsView>) {
        if self.locked(cx) {
            return;
        }
        let strict = self.strict(cx);
        let on = self.status.as_ref().is_some_and(|s| switch_on(s, strict));
        self.save(json!({ "on": !on }), Field::Switch, cx);
    }

    fn saved_port(&self) -> Option<u16> {
        self.status.as_ref().map(|status| status.port)
    }

    /// Enter or blur in Port: a wrong number is not sent.
    fn apply_port(&mut self, cx: &mut Context<SettingsView>) {
        if self.locked(cx) {
            return;
        }
        match parse_port(&self.port.text(cx)) {
            Err(error) => self.port_error = Some(error),
            Ok(port) if self.filled_port == Some(port) || self.saved_port() == Some(port) => {
                self.port_error = None;
            }
            Ok(port) => self.save(json!({ "port": port }), Field::Port, cx),
        }
        cx.notify();
    }

    /// Enter or blur in Allowed host names; the daemon checks each name.
    fn apply_hosts(&mut self, cx: &mut Context<SettingsView>) {
        if self.locked(cx) {
            return;
        }
        let hosts = split_hosts(&self.hosts.text(cx));
        let saved = self.status.as_ref().map(|s| &s.hosts);
        if self.filled_hosts.as_ref() == Some(&hosts) || saved == Some(&hosts) {
            self.hosts_error = None;
            cx.notify();
            return;
        }
        self.save(json!({ "hosts": hosts }), Field::Hosts, cx);
    }

    /// `GET /mobile/devices`, then `POST /mobile/pairing`: a new code replaces the one shown; the
    /// poll starts again. The fresh list is the one the code compares with, so a phone paired
    /// since the page last read (another window, the CLI) is not taken for a new one.
    pub fn pair(&mut self, cx: &mut Context<SettingsView>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        if self.locked(cx) {
            return;
        }
        let devices = source.mobile_devices();
        cx.spawn(async move |view, cx| {
            let before = devices.await.ok().map(|list| list.devices);
            let answer = source.new_pairing().await;
            view.update(cx, |view, cx| view.phone.paired(answer, before, cx))
                .ok();
        })
        .detach();
    }

    /// `before` is the device list read just before the code; None when that read failed.
    fn paired(
        &mut self,
        answer: Result<MobilePairing, ClientError>,
        before: Option<Vec<MobileDevice>>,
        cx: &mut Context<SettingsView>,
    ) {
        if let Some(devices) = before {
            self.devices = devices;
        }
        match answer {
            Ok(pairing) => {
                self.code = Some(ShownCode {
                    pairing,
                    at_start: self.devices.iter().map(|d| d.id.clone()).collect(),
                });
                self.poll = Some(start_poll(cx));
            }
            Err(error) => toast(&reason(&error), ToastTone::Error, cx),
        }
        cx.notify();
    }

    /// One poll: the new list, and whether the code still shows.
    fn polled(
        &mut self,
        answer: Result<MobileDevices, ClientError>,
        cx: &mut Context<SettingsView>,
    ) -> bool {
        if let Ok(list) = answer {
            self.devices = list.devices;
        }
        let shown = self.check_code(cx);
        cx.notify();
        shown
    }

    /// Hides the code once a phone paired (a toast names it) or its time ended. Every read of
    /// the devices calls it, so a read that is not the poll does not lose the toast.
    fn check_code(&mut self, cx: &mut Context<SettingsView>) -> bool {
        let Some(code) = &self.code else {
            return false;
        };
        let new = new_devices(&code.at_start, &self.devices);
        for device in &new {
            toast(
                &format!("Paired {}.", one_line(&device.name)),
                ToastTone::Success,
                cx,
            );
        }
        let shown = code_still_shown(&code.pairing.ends_at, now_ms(), !new.is_empty());
        if !shown {
            self.code = None;
        }
        shown
    }

    /// Drops the code: the poll cannot read any more.
    fn stop_code(&mut self) {
        self.code = None;
    }

    /// Asks first, then `DELETE /mobile/devices/:id`.
    fn ask_revoke(
        &self,
        device: &MobileDevice,
        window: &mut Window,
        cx: &mut Context<SettingsView>,
    ) {
        let view = cx.entity();
        let (id, name) = (device.id.clone(), one_line(&device.name));
        let title = format!("Revoke {name}?");
        Confirm::new(
            title,
            "The phone signs out on its next request.",
            "Revoke",
            move |_, cx| {
                let (id, name) = (id.clone(), name.clone());
                view.update(cx, |view, cx| view.phone.revoke(id, name, cx));
            },
        )
        .sheet()
        .open(window, cx);
    }

    fn revoke(&mut self, id: String, name: String, cx: &mut Context<SettingsView>) {
        let Some(source) = self.dashboard.read(cx).source().cloned() else {
            return;
        };
        let answer = source.revoke_mobile_device(&id);
        cx.spawn(async move |view, cx| {
            let answer = answer.await;
            view.update(cx, |view, cx| {
                match answer {
                    Ok(()) => toast(&format!("Revoked {name}."), ToastTone::Success, cx),
                    Err(error) => toast(&reason(&error), ToastTone::Error, cx),
                }
                view.phone.refresh(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The Tab ring of the page, in the order drawn. Locked controls are left out.
    pub fn stops(&self, cx: &App) -> Vec<FocusHandle> {
        let mut stops = Vec::new();
        if self.problem.is_some() {
            stops.push(self.retry_focus.clone());
        }
        if !self.locked(cx) {
            stops.push(self.switch_focus.clone());
            stops.push(self.port.focus_handle(cx));
            stops.push(self.hosts.focus_handle(cx));
            if self.status.as_ref().is_some_and(|s| s.on) {
                stops.push(self.pair_focus.clone());
            }
            if self.code.is_some() {
                stops.push(self.copy_code_focus.clone());
            }
        }
        stops.extend(self.revoke_stops.iter().take(self.devices.len()).cloned());
        stops.push(self.copy_command_focus.clone());
        stops
    }
}

/// Reads the devices every `POLL` until `polled` says the code is gone.
fn start_poll(cx: &mut Context<SettingsView>) -> Task<()> {
    cx.spawn(async move |view, cx| {
        loop {
            cx.background_executor().timer(POLL).await;
            let read = view.update(cx, |view, cx| {
                let dashboard = view.phone.dashboard.read(cx);
                // Settings can close without a render that calls `hidden`.
                let page = dashboard.settings.as_ref();
                let strict = view.phone.strict(cx);
                let go_on = poll_goes_on(view.phone.code.is_some(), page, strict);
                let source = dashboard.source().cloned().filter(|_| go_on);
                if source.is_none() {
                    view.phone.stop_code();
                    cx.notify();
                }
                source.map(|source| source.mobile_devices())
            });
            let Ok(Some(answer)) = read else {
                return;
            };
            let answer = answer.await;
            let shown = view.update(cx, |view, cx| view.phone.polled(answer, cx));
            if !matches!(shown, Ok(true)) {
                return;
            }
        }
    })
}

fn copy(text: String, done: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
    toast(done, ToastTone::Success, cx);
}

/// Enter with no modifier: Port and Allowed host names apply on it.
fn is_enter(event: &KeyDownEvent) -> bool {
    let keys = &event.keystroke;
    keys.key == "enter" && !keys.modifiers.modified()
}

#[path = "settings_phone_render.rs"]
mod render;

#[cfg(test)]
#[path = "settings_phone_tests.rs"]
mod tests;
