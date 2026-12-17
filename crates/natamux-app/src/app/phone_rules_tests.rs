use natamux_client::ClientError;
use natamux_proto::projects::mobile::{MobileDevice, MobileStatus};

use super::*;

fn status(on: bool, running: bool) -> MobileStatus {
    MobileStatus {
        on,
        port: 4318,
        running,
        ..MobileStatus::default()
    }
}

#[test]
fn a_port_is_a_number_from_1024_to_65535() {
    assert_eq!(parse_port("4400"), Ok(4400));
    assert_eq!(parse_port(" 1024 "), Ok(1024));
    assert_eq!(parse_port("65535"), Ok(65535));
    for wrong in ["80", "1023", "65536", "abc", "", "44.5", "-1"] {
        assert_eq!(parse_port(wrong), Err(PORT_ERROR.to_owned()), "{wrong:?}");
    }
}

#[test]
fn host_names_split_by_commas_and_spaces() {
    assert_eq!(
        split_hosts("mac.tail1234.ts.net, other"),
        vec!["mac.tail1234.ts.net", "other"]
    );
    assert_eq!(split_hosts(" a ,,b\tc\n"), vec!["a", "b", "c"]);
    assert!(split_hosts("").is_empty());
    assert!(split_hosts(" , ").is_empty());
    assert_eq!(hosts_text(&["a".into(), "b".into()]), "a, b");
}

#[test]
fn the_status_line_has_three_states() {
    assert_eq!(
        status_line(&status(true, true), false),
        ("Running on 127.0.0.1:4318".to_owned(), StatusTone::Running)
    );
    assert_eq!(
        status_line(&status(false, false), false),
        ("Off".to_owned(), StatusTone::Off)
    );
    assert_eq!(
        status_line(&status(true, false), false),
        (
            "Saved as on, but not running".to_owned(),
            StatusTone::NotRunning
        )
    );
}

#[test]
fn strict_never_shows_running() {
    let (text, tone) = status_line(&status(true, true), true);
    assert_eq!(tone, StatusTone::NotRunning, "{text}");
    assert!(switch_on(&status(true, true), false));
    assert!(!switch_on(&status(true, true), true));
    assert!(
        !switch_on(&status(true, false), false),
        "saved on, not running"
    );
}

fn phone(id: &str) -> MobileDevice {
    MobileDevice {
        id: id.into(),
        name: id.into(),
        ..MobileDevice::default()
    }
}

#[test]
fn a_code_hides_when_its_time_ends_or_a_phone_pairs() {
    let ends = "2027-01-15T08:05:00.000Z";
    let ends_ms = natamux_app_time(ends);
    assert!(code_still_shown(ends, ends_ms - 1, false));
    assert!(!code_still_shown(ends, ends_ms, false), "time passed");
    assert!(!code_still_shown(ends, ends_ms - 1, true), "a phone paired");
    assert!(!code_still_shown("not a time", 0, false));
}

#[test]
fn a_new_phone_is_found_by_id_also_after_a_revoke() {
    let start: std::collections::BTreeSet<String> = ["d1".into(), "d2".into()].into();
    assert!(new_devices(&start, &[phone("d1"), phone("d2")]).is_empty());
    assert!(new_devices(&start, &[phone("d1")]).is_empty(), "a revoke");
    let after = [phone("d1"), phone("d3")];
    let found: Vec<&str> = new_devices(&start, &after)
        .iter()
        .map(|d| d.id.as_str())
        .collect();
    assert_eq!(found, ["d3"], "same count, one new");
}

fn natamux_app_time(iso: &str) -> i64 {
    crate::tasks::task_time::parse_iso_ms(iso).unwrap()
}

#[test]
fn the_end_line_counts_whole_minutes_up() {
    let ends = "2027-01-15T08:05:00.000Z";
    let ends_ms = natamux_app_time(ends);
    assert_eq!(
        ends_text(ends, ends_ms - 300_000),
        "Ends in 5 min \u{b7} works once"
    );
    assert_eq!(
        ends_text(ends, ends_ms - 61_000),
        "Ends in 2 min \u{b7} works once"
    );
    assert_eq!(
        ends_text(ends, ends_ms - 1_000),
        "Ends in 1 min \u{b7} works once"
    );
}

#[test]
fn the_address_line_uses_the_first_host() {
    assert_eq!(
        address_text(&["mac.ts.net".into(), "b".into()]),
        "Open https://mac.ts.net on the phone"
    );
    assert_eq!(
        address_text(&[]),
        "Open your Tailscale address on the phone"
    );
}

#[test]
fn the_serve_command_has_the_port() {
    assert_eq!(
        serve_command(4400),
        "tailscale serve --bg --https=443 http://127.0.0.1:4400"
    );
}

#[test]
fn a_device_name_stays_on_one_line() {
    assert_eq!(
        one_line("Mine\nd2\u{1b}[2J\u{2028}x"),
        "Mine\\nd2\\u{1b}[2J\\u{2028}x"
    );
    assert_eq!(one_line("iPhone"), "iPhone");
}

#[test]
fn a_device_row_says_when_it_paired_and_was_seen() {
    let device = MobileDevice {
        id: "d1".into(),
        name: "Phone".into(),
        created_at: "2027-01-12T08:00:00.000Z".into(),
        last_seen: "2027-01-15T07:55:00.000Z".into(),
    };
    let now = natamux_app_time("2027-01-15T08:00:00.000Z");
    assert_eq!(
        device_help(&device, now),
        "Paired 3d ago \u{b7} last seen 5m ago"
    );
}

#[test]
fn an_older_daemon_asks_for_an_update() {
    let missing = ClientError::Status {
        status: 404,
        message: "Not found".into(),
    };
    assert_eq!(read_problem(&missing), NO_PHONE_PAGE);
    let other = ClientError::Status {
        status: 500,
        message: "Boom".into(),
    };
    assert_eq!(read_problem(&other), "Boom");
}

#[test]
fn the_poll_stops_when_the_code_or_the_phone_page_is_gone() {
    use crate::app::settings_rules::SettingsPage;
    assert!(poll_goes_on(true, Some(&SettingsPage::Phone), false));
    assert!(
        !poll_goes_on(false, Some(&SettingsPage::Phone), false),
        "no code"
    );
    assert!(
        !poll_goes_on(true, Some(&SettingsPage::General), false),
        "other page"
    );
    assert!(!poll_goes_on(true, None, false), "Settings closed");
}

// Regression (T-0472 F12): Strict hid the code, but the poll read the devices every 3 s on.
#[test]
fn the_poll_stops_in_strict_mode() {
    use crate::app::settings_rules::SettingsPage;
    assert!(!poll_goes_on(true, Some(&SettingsPage::Phone), true));
}
