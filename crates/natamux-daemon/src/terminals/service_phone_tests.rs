use std::sync::Arc;

use natamux_pty::{Pty, PtyEvents, Signal, SpawnOptions};

use super::PHONE_HOLD_MS;
use crate::shared::scheduler::Scheduler;
use crate::terminals::service::{AttachOptions, TerminalOptions, TerminalService};
use crate::terminals::shells::{Detach, lock};
use crate::terminals::types::{ClientRef, Frame, Size, TerminalClient};

struct StillPty;

impl Pty for StillPty {
    fn start(&mut self, _events: PtyEvents) {}
    fn write(&mut self, _data: &[u8]) {}
    fn resize(&mut self, _cols: u16, _rows: u16) {}
    fn pause(&mut self) {}
    fn resume(&mut self) {}
    fn kill(&mut self, _signal: Signal) {}
}

struct Nobody;

impl TerminalClient for Nobody {
    fn send(&self, _frame: Frame) {}
}

fn spawn(_: SpawnOptions) -> std::io::Result<Box<dyn Pty>> {
    Ok(Box::new(StillPty))
}

const TASK: &str = "T-0001";
const DESK: Size = Size {
    cols: 120,
    rows: 32,
};
const SIDE: Size = Size {
    cols: 100,
    rows: 30,
};
const PHONE: Size = Size { cols: 44, rows: 38 };
const TURNED: Size = Size { cols: 80, rows: 20 };

fn service() -> TerminalService {
    TerminalService::new(TerminalOptions {
        spawn: Arc::new(spawn),
        workspace_of: Arc::new(|task| Ok(format!("/work/{task}").into())),
        env: Default::default(),
        scheduler: Scheduler::manual(),
        on_output: None,
        is_ended: None,
        bus: None,
        on_output_idle: None,
        on_exit: None,
        trace_input: false,
        screens_in: None,
    })
}

fn attach(service: &TerminalService, size: Size) -> (ClientRef, Detach) {
    let client: ClientRef = Arc::new(Nobody);
    let detach = service
        .attach(
            TASK,
            Arc::clone(&client),
            size,
            "1",
            AttachOptions::default(),
        )
        .unwrap();
    (client, detach)
}

/// The shell's size, whether the phone holds it, and whether the Mac took it back.
fn state(service: &TerminalService) -> (Size, bool, bool) {
    let read = service.screen_rows(TASK, "1", 1, None).unwrap();
    (read.size, read.phone, read.taken)
}

fn advance(service: &TerminalService, ms: u64) {
    service.inner.options.scheduler.advance(ms);
}

#[test]
fn a_phone_read_holds_the_shell_at_the_phone_size_and_renews_it() {
    let service = service();
    let (_desk, _detach) = attach(&service, DESK);
    service.phone_size(TASK, "1", PHONE, false);
    assert_eq!(state(&service), (PHONE, true, false));
    advance(&service, PHONE_HOLD_MS - 1);
    service.phone_size(TASK, "1", PHONE, false);
    advance(&service, PHONE_HOLD_MS - 1);
    assert_eq!(state(&service), (PHONE, true, false));
    // The phone size is never the claimed size: a new shell starts at the desktop's.
    assert_eq!(*lock(&service.inner.claimed_size), Some(DESK));
    advance(&service, 1);
    assert_eq!(state(&service), (DESK, false, false));
}

#[test]
fn a_rotated_phone_resizes_again_and_the_end_still_restores_the_desktop_size() {
    let service = service();
    let (_desk, _detach) = attach(&service, DESK);
    service.phone_size(TASK, "1", PHONE, false);
    service.phone_size(TASK, "1", TURNED, false);
    assert_eq!(state(&service), (TURNED, true, false));
    // A second phone: the latest read wins.
    service.phone_size(TASK, "1", PHONE, false);
    assert_eq!(state(&service), (PHONE, true, false));
    advance(&service, PHONE_HOLD_MS);
    assert_eq!(state(&service), (DESK, false, false));
}

#[test]
fn a_timeout_with_no_desktop_client_restores_the_size_from_before() {
    let service = service();
    let (_side, detach) = attach(&service, SIDE);
    detach.detach();
    service.phone_size(TASK, "1", PHONE, false);
    assert_eq!(state(&service).0, PHONE);
    advance(&service, PHONE_HOLD_MS);
    assert_eq!(state(&service), (SIDE, false, false));
}

#[test]
fn a_desktop_detach_during_a_hold_keeps_the_phone_size_until_the_end() {
    let service = service();
    let (_side, _side_detach) = attach(&service, SIDE);
    let (_desk, desk_detach) = attach(&service, DESK);
    service.phone_size(TASK, "1", PHONE, false);
    desk_detach.detach();
    assert_eq!(state(&service), (PHONE, true, false));
    advance(&service, PHONE_HOLD_MS);
    assert_eq!(state(&service), (SIDE, false, false));
}

#[test]
fn typing_on_the_mac_takes_the_size_back_until_fit_or_a_new_visit() {
    let service = service();
    let (desk, _detach) = attach(&service, DESK);
    service.phone_size(TASK, "1", PHONE, false);
    service.input(TASK, "1", Some(&desk), "a");
    assert_eq!(state(&service), (DESK, false, true));
    service.phone_size(TASK, "1", PHONE, false);
    assert_eq!(state(&service), (DESK, false, true));
    service.phone_size(TASK, "1", PHONE, true);
    assert_eq!(state(&service), (PHONE, true, false));

    service.resize(TASK, "1", Some(&desk), SIDE);
    assert_eq!(state(&service), (SIDE, false, true));
    advance(&service, PHONE_HOLD_MS - 1);
    service.phone_size(TASK, "1", PHONE, false);
    assert_eq!(state(&service), (SIDE, false, true));
    // No read for a whole hold: the next one is a new visit.
    advance(&service, PHONE_HOLD_MS);
    service.phone_size(TASK, "1", PHONE, false);
    assert_eq!(state(&service), (PHONE, true, false));
}

/// M3 of the manual test: Copilot CLI asks for the cursor and colours after the hold's resize,
/// and the Mac pane's answers ended the hold at once.
#[test]
fn answers_of_the_mac_pane_keep_the_hold_and_typing_still_ends_it() {
    let service = service();
    let (desk, _detach) = attach(&service, DESK);
    service.phone_size(TASK, "1", PHONE, false);
    service.input(
        TASK,
        "1",
        Some(&desk),
        "\x1b[5;1R\x1b]11;rgb:ffff/ffff/ffff\x1b\\",
    );
    service.input(TASK, "1", Some(&desk), "\x1b[I");
    assert_eq!(state(&service), (PHONE, true, false));
    service.input(TASK, "1", Some(&desk), "a");
    assert_eq!(state(&service), (DESK, false, true));
}

/// A19: real Mac input that starts like an answer, or uses escape codes, still ends the hold.
#[test]
fn mixed_mouse_paste_and_arrow_input_from_the_mac_ends_the_hold() {
    for data in [
        "\x1b[3;1Rx",
        "\x1b[<0;10;5M",
        "\x1b[200~hi\x1b[201~",
        "\x1b[A",
    ] {
        let service = service();
        let (desk, _detach) = attach(&service, DESK);
        service.phone_size(TASK, "1", PHONE, false);
        service.input(TASK, "1", Some(&desk), data);
        assert_eq!(state(&service), (DESK, false, true), "{data:?}");
    }
}

/// A20: with no hold, an answer claims the size as before the change.
#[test]
fn an_answer_with_no_hold_claims_the_size_as_before() {
    let service = service();
    let (desk, _desk_detach) = attach(&service, DESK);
    let (_side, _side_detach) = attach(&service, SIDE);
    assert_eq!(state(&service).0, SIDE);
    service.input(TASK, "1", Some(&desk), "\x1b[5;1R");
    assert_eq!(state(&service), (DESK, false, false));
}

#[test]
fn a_desktop_show_with_a_size_takes_the_size_back() {
    let service = service();
    let (desk, _detach) = attach(&service, DESK);
    service.phone_size(TASK, "1", PHONE, false);
    service.visible(TASK, "1", &desk, true, Some(SIDE), false);
    assert_eq!(state(&service), (SIDE, false, true));
    // A show with no size claims nothing, so it ends no hold.
    service.phone_size(TASK, "1", PHONE, true);
    service.visible(TASK, "1", &desk, true, None, false);
    assert_eq!(state(&service), (PHONE, true, false));
}

#[test]
fn a_closed_shell_drops_its_hold() {
    let service = service();
    let (_desk, _detach) = attach(&service, DESK);
    service.phone_size(TASK, "1", PHONE, false);
    let session = service.inner.get(TASK, "1").unwrap();
    service.close_one(TASK, "1");
    assert!(lock(&session).phone.hold.is_none());
    advance(&service, PHONE_HOLD_MS);
    assert_eq!(lock(&session).size, PHONE);
    // A read of a shell that is not open does nothing.
    service.phone_size(TASK, "1", TURNED, false);
    assert!(service.screen_rows(TASK, "1", 1, None).is_none());
}

#[test]
fn the_log_lines_name_the_shell_the_sizes_and_the_reason() {
    assert_eq!(
        super::hold_line(TASK, "2", DESK, PHONE),
        "terminal T-0001/2: phone hold 120x32 -> 44x38"
    );
    assert_eq!(
        super::ended_line(TASK, "2", super::HoldEnd::Timeout),
        "terminal T-0001/2: phone hold ended (timeout)"
    );
    assert_eq!(
        super::ended_line(TASK, "2", super::HoldEnd::Mac),
        "terminal T-0001/2: phone hold ended (mac)"
    );
}
