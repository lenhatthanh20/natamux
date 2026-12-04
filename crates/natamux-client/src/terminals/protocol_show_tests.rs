//! Coming on screen and leaving it: which size goes to the shell, and when.

use super::tests::open;
use super::*;

/// The terminal is on screen, with no size.
fn shown() -> ClientMessage {
    ClientMessage::Visible {
        visible: true,
        cols: None,
        rows: None,
        park: false,
    }
}

// T-0403: a show sent the size from before the terminal was hidden, and the real one after the
// layout: two resizes, and Claude Code drew everything again at each.
#[test]
fn coming_on_screen_sends_no_size_until_the_layout_confirms_it() {
    let mut protocol = Protocol::new("1", 80, 24, true);
    open(&mut protocol);
    protocol.set_visible(false);
    assert_eq!(protocol.set_visible(true).send, [shown()]);
    // Focus and typing do not send the old size either.
    assert!(protocol.claim_size().send.is_empty());
    assert_eq!(
        protocol.input("x").send,
        [ClientMessage::Input { data: "x".into() }]
    );
    assert!(
        protocol.resize(80, 24).send.is_empty(),
        "the size the shell already has is not sent again"
    );
    assert_eq!(
        protocol.claim_size().send,
        [ClientMessage::Resize { cols: 80, rows: 24 }],
        "confirmed: focus claims again"
    );

    protocol.set_visible(false);
    assert_eq!(protocol.set_visible(true).send, [shown()]);
    assert_eq!(
        protocol.resize(100, 30).send,
        [ClientMessage::Resize {
            cols: 100,
            rows: 30
        }],
        "one resize, at the new size"
    );
}

#[test]
fn coming_on_screen_claims_the_size_at_its_layout_and_leaving_says_so() {
    let mut protocol = Protocol::new("1", 80, 24, false);
    open(&mut protocol);
    assert!(
        protocol.resize(100, 30).send.is_empty(),
        "a hidden terminal does not resize"
    );
    assert_eq!(protocol.set_visible(true).send, [shown()]);
    assert_eq!(
        protocol.resize(100, 30).send,
        [ClientMessage::Resize {
            cols: 100,
            rows: 30
        }],
        "it never claimed: its first layout does"
    );
    assert_eq!(
        protocol.resize(110, 30).send,
        [ClientMessage::Resize {
            cols: 110,
            rows: 30
        }]
    );
    assert!(
        protocol.resize(110, 30).send.is_empty(),
        "same size twice sends once"
    );
    assert_eq!(
        protocol.set_visible(false).send,
        [ClientMessage::Visible {
            visible: false,
            cols: None,
            rows: None,
            park: true,
        }]
    );
}

#[test]
fn a_claim_during_a_catch_up_waits_for_its_end() {
    let mut protocol = Protocol::new("1", 80, 24, false);
    open(&mut protocol);
    protocol.server(ServerMessage::Snapshot { cols: 90, rows: 20 });
    assert!(protocol.set_visible(true).send.is_empty());
    // The layout came during the catch-up.
    assert!(protocol.resize(80, 24).send.is_empty());
    protocol.server(ServerMessage::Replayed { offset: 1 });
    let step = protocol.caught_up(1);
    assert_eq!(
        step.send,
        [
            ClientMessage::Ack { offset: 1 },
            ClientMessage::Visible {
                visible: true,
                cols: Some(80),
                rows: Some(24),
                park: false,
            },
        ]
    );
}

#[test]
fn a_show_during_a_catch_up_with_no_layout_yet_sends_no_size_at_its_end() {
    let mut protocol = Protocol::new("1", 80, 24, false);
    open(&mut protocol);
    protocol.server(ServerMessage::Snapshot { cols: 90, rows: 20 });
    assert!(protocol.set_visible(true).send.is_empty());
    protocol.server(ServerMessage::Replayed { offset: 1 });
    assert_eq!(
        protocol.caught_up(1).send,
        [ClientMessage::Ack { offset: 1 }, shown()]
    );
    assert_eq!(
        protocol.resize(100, 30).send,
        [ClientMessage::Resize {
            cols: 100,
            rows: 30
        }]
    );
}
