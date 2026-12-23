//! Sends the alert to the phones that asked for it. The push has no content: the push service
//! learns only that and when a phone was alerted, and the page's service worker shows a fixed text.

use std::io::Write;
use std::process::{Command, Stdio};

use natamux_core::egress::{Target, enforce, host_matches};
use natamux_core::offline::offline;
use natamux_core::security::{Egress, NetworkSettings, network_in};

use super::audit::{self, Event};
use super::listener::strict;
use super::settings::host_ok;
use crate::http::server::AppState;
use crate::shared::jobs::system_clock;

/// The push services of the browsers: Safari, Chrome, Firefox and Edge. A phone names the address
/// itself, so anything else is refused: the daemon must not call a host of the local network.
const PUSH_HOSTS: [&str; 4] = [
    "*.push.apple.com",
    "fcm.googleapis.com",
    "*.push.services.mozilla.com",
    "*.notify.windows.com",
];
const MAX_ENDPOINT: usize = 2048;
/// How long a push service keeps the alert for a phone that is off. Later it would be old news.
const KEEP_SECONDS: &str = "14400";

/// The host of a push address, None when Natamux does not send to it: only https, on the usual
/// port, and only to a push service it knows.
pub(super) fn push_host(endpoint: &str) -> Option<&str> {
    let (host, path) = endpoint.strip_prefix("https://")?.split_once('/')?;
    // A quote or a line break would end the line of the curl config.
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~:/%=+?&".contains(&byte);
    let known = PUSH_HOSTS.iter().any(|rule| host_matches(rule, host));
    let fits = endpoint.len() <= MAX_ENDPOINT && !path.is_empty() && path.bytes().all(plain);
    (host_ok(host) && known && fits).then_some(host)
}

/// Whether the network settings let an alert go to `host`, and the settings themselves.
pub(super) fn allowed(state: &AppState, host: &str) -> Result<NetworkSettings, String> {
    let mut policy = network_in(&state.data_dir, strict(state));
    if offline() {
        policy.egress = Egress::Loopback;
    }
    enforce(&policy, &Target::Push { host })?;
    Ok(policy)
}

/// The request, without its address and signature: other users of the machine can read a command
/// line, so those two go through stdin.
fn curl(policy: &NetworkSettings) -> Command {
    let mut command = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    // First, or curl reads a `.curlrc` that could add a proxy or a config of its own.
    command.arg("--disable");
    command.args(["--silent", "--proto", "=https", "--max-time", "30"]);
    // The alert is sent once, so a push service that is busy is asked again. With no limit, curl
    // waits as long as the service says, which can be hours.
    command.args(["--retry", "2", "--retry-max-time", "60"]);
    command.args(["--data", "", "--header", "Content-Type:"]);
    command.args(["--header", "Urgency: high"]);
    command.args(["--header", &format!("TTL: {KEEP_SECONDS}")]);
    let agent = format!("Natamux/{}", env!("CARGO_PKG_VERSION"));
    command.args(["--user-agent", &agent]);
    if let Some(proxy) = &policy.proxy {
        command.args(["--proxy", proxy]);
    }
    let nowhere = if cfg!(windows) { "NUL" } else { "/dev/null" };
    command.args(["--output", nowhere]);
    command.args(["--write-out", "%{http_code}", "--config", "-"]);
    command
}

fn config_of(endpoint: &str, authorization: &str) -> String {
    format!("url = \"{endpoint}\"\nheader = \"Authorization: {authorization}\"\n")
}

/// The HTTP status of the push service; 0 when it was not reached.
fn send(state: &AppState, endpoint: &str) -> Result<u16, String> {
    let host = push_host(endpoint).ok_or("the push address is not allowed")?;
    let policy = allowed(state, host)?;
    let now = system_clock()() / 1000;
    let config = config_of(endpoint, &state.mobile.signer.authorization(host, now)?);
    let mut child = curl(&policy)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("curl could not start: {error}"))?;
    let stdin = child.stdin.take();
    let written = stdin.map(|mut stdin| stdin.write_all(config.as_bytes()));
    let output = child
        .wait_with_output()
        .map_err(|error| format!("curl failed: {error}"))?;
    if !matches!(written, Some(Ok(()))) {
        return Err("curl did not take the request".into());
    }
    let status = String::from_utf8_lossy(&output.stdout);
    Ok(status.trim().parse().unwrap_or(0))
}

/// Alerts every phone with its switch on. It waits for the network, so it never runs on the
/// thread of the timers.
pub(super) fn alert_phones(state: &AppState) {
    // With the page off there is nothing to open, and Strict keeps the phone out.
    if !state.mobile.settings().on || strict(state) {
        return;
    }
    let devices = &state.mobile.devices;
    for (device, endpoint) in devices.push_targets() {
        let result = match send(state, &endpoint) {
            Ok(200..=299) => "ok",
            // The phone took the alerts back, or its browser changed the address.
            Ok(404 | 410) => {
                if let Err(error) = devices.drop_push(&endpoint) {
                    eprintln!("The device list could not be saved: {error}");
                }
                "gone"
            }
            Ok(status) => {
                eprintln!("The alert to phone {device} was not taken: HTTP {status}");
                "error"
            }
            Err(error) => {
                eprintln!("The alert to phone {device} was not sent: {error}");
                "error"
            }
        };
        let event = Event {
            name: "alert",
            device: Some(&device),
            task: None,
            len: None,
            result,
        };
        audit::write(&state.data_dir, &event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_addresses_of_known_push_services_are_taken() {
        for (host, path) in [
            ("web.push.apple.com", "QGx-1_a"),
            ("fcm.googleapis.com", "fcm/send/c:APA91"),
            ("updates.push.services.mozilla.com", "wpush/v2/gAA"),
            ("wns2-am3p.notify.windows.com", "w/?token=BQ%3d"),
        ] {
            let url = format!("https://{host}/{path}");
            assert_eq!(push_host(&url), Some(host), "{url}");
        }
        for url in [
            "",
            "http://web.push.apple.com/a",
            "https://web.push.apple.com",
            "https://web.push.apple.com/",
            "https://web.push.apple.com:8443/a",
            "https://user@web.push.apple.com/a",
            "https://push.apple.com.evil.example/a",
            "https://evilpush.apple.com/a",
            "https://evil.example?x.push.apple.com/a",
            "https://127.0.0.1/a",
            "https://localhost/a",
            "https://192.168.1.1/a",
            "https://[::1]/a",
            "https://mac.tail1.ts.net/a",
            "https://web.push.apple.com/a\"\noutput = \"/tmp/x",
            "https://web.push.apple.com/a b",
            "https://web.push.apple.com/{a,b}",
            "file:///etc/passwd",
        ] {
            assert_eq!(push_host(url), None, "{url}");
        }
        let long = format!("https://web.push.apple.com/{}", "a".repeat(MAX_ENDPOINT));
        assert_eq!(push_host(&long), None);
    }

    #[test]
    fn curl_follows_nothing_and_shows_no_secret_on_its_command_line() {
        let mut policy = NetworkSettings::defaults(false);
        policy.proxy = Some("http://proxy.corp:3128".into());
        let command = curl(&policy);
        let args: Vec<_> = command.get_args().filter_map(|arg| arg.to_str()).collect();
        assert_eq!(args[0], "--disable");
        assert!(!args.contains(&"--location"), "{args:?}");
        for pair in [
            ["--proto", "=https"],
            ["--data", ""],
            ["--header", "TTL: 14400"],
            ["--proxy", "http://proxy.corp:3128"],
            ["--config", "-"],
        ] {
            assert!(args.windows(2).any(|two| two == pair), "{pair:?}");
        }
        assert_eq!(
            config_of("https://web.push.apple.com/a", "vapid t=x, k=y"),
            "url = \"https://web.push.apple.com/a\"\nheader = \"Authorization: vapid t=x, k=y\"\n"
        );
    }
}
