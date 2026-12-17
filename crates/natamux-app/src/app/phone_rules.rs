//! The rules of Settings > Phone (T-0474): the port and host fields, the status line, how long a
//! pairing code shows, and the texts of the page. No gpui, no clock: callers pass the time.

use std::collections::BTreeSet;

use natamux_client::ClientError;
use natamux_proto::projects::mobile::{MobileDevice, MobileStatus};

use super::settings_rules::SettingsPage;
use super::source::reason;
use crate::tasks::task_time::{AgeStyle, format_age, parse_iso_ms};

pub const PORT_ERROR: &str = "Use a port from 1024 to 65535.";
pub const NO_PHONE_PAGE: &str = "This daemon has no phone page. Update Natamux.";

/// The state the status line under the switch shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    Running,
    Off,
    NotRunning,
}

/// The Port field: the daemon takes 1024 to 65535.
pub fn parse_port(text: &str) -> Result<u16, String> {
    text.trim()
        .parse::<u16>()
        .ok()
        .filter(|port| *port >= 1024)
        .ok_or_else(|| PORT_ERROR.to_owned())
}

/// The Allowed host names field: names split by commas or spaces. The daemon checks each one.
pub fn split_hosts(text: &str) -> Vec<String> {
    text.split(|c: char| c == ',' || c.is_whitespace())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The field's text for the saved names.
pub fn hosts_text(hosts: &[String]) -> String {
    hosts.join(", ")
}

/// `strict`: the daemon stops the listener within a second of Strict, so a read just after it
/// may still say running.
pub fn status_line(status: &MobileStatus, strict: bool) -> (String, StatusTone) {
    match (status.on, status.running && !strict) {
        (_, true) => (
            format!("Running on 127.0.0.1:{}", status.port),
            StatusTone::Running,
        ),
        (false, false) => ("Off".to_owned(), StatusTone::Off),
        (true, false) => (
            "Saved as on, but not running".to_owned(),
            StatusTone::NotRunning,
        ),
    }
}

/// The phones that paired since the code showed: ids not in the list of that moment. By id, not
/// by count, so a revoke meanwhile does not hide a pair.
pub fn new_devices<'a>(
    at_start: &BTreeSet<String>,
    devices: &'a [MobileDevice],
) -> Vec<&'a MobileDevice> {
    devices
        .iter()
        .filter(|device| !at_start.contains(&device.id))
        .collect()
}

/// A code shows until its end time, or until a phone pairs.
pub fn code_still_shown(ends_at: &str, now_ms: i64, paired: bool) -> bool {
    parse_iso_ms(ends_at).is_some_and(|ends| now_ms < ends) && !paired
}

/// The pairing poll reads on only while a code shows and the Phone page is on screen: a hidden
/// page or closed Settings must not read the devices every few seconds. Strict hides the code,
/// so it stops the poll too.
pub fn poll_goes_on(code_shown: bool, page: Option<&SettingsPage>, strict: bool) -> bool {
    code_shown && page == Some(&SettingsPage::Phone) && !strict
}

/// The switch shows on only while the page runs, so one click after Strict or a port clash
/// sends `on: true`, which makes the daemon start the listener again.
pub fn switch_on(status: &MobileStatus, strict: bool) -> bool {
    status.on && status.running && !strict
}

/// The line under the code. Minutes, not a clock time: the app has no local time zone helper.
pub fn ends_text(ends_at: &str, now_ms: i64) -> String {
    let left = parse_iso_ms(ends_at).map_or(0, |ends| ends - now_ms);
    let minutes = (left + 59_999).div_euclid(60_000).max(1);
    format!("Ends in {minutes} min \u{b7} works once")
}

/// Where the phone goes: the first allowed host, as `tailscale serve` gives it HTTPS.
pub fn address_text(hosts: &[String]) -> String {
    match hosts.first() {
        Some(host) => format!("Open https://{host} on the phone"),
        None => "Open your Tailscale address on the phone".to_owned(),
    }
}

/// The Set up line's command for the current port.
pub fn serve_command(port: u16) -> String {
    format!("tailscale serve --bg --https=443 http://127.0.0.1:{port}")
}

/// A phone names itself: controls and line breaks are escaped, so a name stays one line.
pub fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                c.escape_default().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// A Paired phones row's help line.
pub fn device_help(device: &MobileDevice, now_ms: i64) -> String {
    let age = |time: &str| format_age(time, now_ms, AgeStyle::Long, 0);
    format!(
        "Paired {} \u{b7} last seen {}",
        age(&device.created_at),
        age(&device.last_seen)
    )
}

/// The text of the read alert. A daemon from before the phone page answers 404.
pub fn read_problem(error: &ClientError) -> String {
    match error {
        ClientError::Status { status: 404, .. } => NO_PHONE_PAGE.to_owned(),
        other => reason(other),
    }
}

#[cfg(test)]
#[path = "phone_rules_tests.rs"]
mod tests;
