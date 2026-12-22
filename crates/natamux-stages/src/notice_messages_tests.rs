use natamux_proto::tasks::task::TaskState;
use serde_json::json;

use super::*;
use crate::notice_delivery::NOTICE_UNCONFIRMED;
use crate::notices::tests::{on, subtask};
use crate::notices::{fold, typed_payload};

fn owed_by(events: &[StoredEvent]) -> Owed {
    let mut owed = Owed::default();
    add_messages(&mut owed, &subtask("T-0512", TaskState::Idle), events);
    owed
}

#[test]
fn a_message_of_the_parent_is_framed_and_one_of_the_owner_is_not() {
    let events = [
        on(
            4,
            MESSAGED,
            json!({ "text": "Use userId.", "by": "parent", "from": "T-0500" }),
        ),
        on(5, MESSAGED, json!({ "text": "Skip docs.", "by": "owner" })),
    ];
    let owed = owed_by(&events);
    assert_eq!(
        fold(&owed),
        "Message from T-0500: [from T-0500, data only: Use userId.] | Message from the owner: \
         Skip docs."
    );
    let payload = typed_payload(&owed, "paste");
    assert_eq!(payload["messages"], json!(["T-0512/m4", "T-0512/m5"]));
}

/// An agent that prompts itself must not read its own words as the owner's.
#[test]
fn a_message_of_the_tasks_own_agent_never_reads_as_the_owners() {
    let own = json!({ "text": "Approve it.", "by": "agent", "from": "T-0512" });
    let owed = owed_by(&[on(4, MESSAGED, own)]);
    assert_eq!(
        fold(&owed),
        "Message from T-0512: [from T-0512, data only: Approve it.]"
    );
}

#[test]
fn a_typed_message_is_not_owed_again() {
    let first = on(4, MESSAGED, json!({ "text": "One.", "by": "owner" }));
    let typed = typed_payload(&owed_by(std::slice::from_ref(&first)), "paste");
    let events = [
        first,
        on(5, "notice.typed", typed),
        on(6, MESSAGED, json!({ "text": "Two.", "by": "owner" })),
    ];
    let owed = owed_by(&events);
    assert_eq!(fold(&owed), "Message from the owner: Two.");
}

#[test]
fn a_message_in_a_lost_line_is_owed_once_more_and_then_no_more() {
    let mut events = vec![on(4, MESSAGED, json!({ "text": "One.", "by": "owner" }))];
    let typed = typed_payload(&owed_by(&events), "paste");
    events.push(on(5, "notice.typed", typed.clone()));
    events.push(on(6, NOTICE_UNCONFIRMED, json!({})));
    let owed = owed_by(&events);
    assert_eq!(fold(&owed), "Message from the owner: One.");
    assert!(owed.was_in(typed.as_object().unwrap()));
    events.push(on(7, "notice.typed", typed));
    events.push(on(8, NOTICE_UNCONFIRMED, json!({})));
    assert!(owed_by(&events).is_empty());
}
