//! The messages of `natamux task tell`: what a parent, or the owner, says to a subtask while it
//! works (docs/design-delegation.md, section 6.7), and the prompts of `natamux agent start` for an
//! agent that works already, in any task. The queue types them at its next idle.

use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::tasks::task::Task;

use crate::data_frame::data_frame;
use crate::notice_delivery::Lines;
use crate::notice_pieces::{of_kind, text_of};
use crate::notices::{Owed, Piece};

pub const MESSAGED: &str = "task.messaged";

/// Adds the messages that no line told the task. The `seq` of the event makes the
/// id, so two messages never share one.
pub fn add_messages(owed: &mut Owed, task: &Task, events: &[StoredEvent]) {
    let seen = Lines::of(events).listed("messages");
    for stored in of_kind(events, MESSAGED) {
        let id = format!("{}/m{}", task.id, stored.seq);
        let Some(text) = text_of(stored, "text").filter(|_| !seen.contains(&id)) else {
            continue;
        };
        // `agent`: the task's own agent. Its text must not read as the owner's.
        let text = if matches!(text_of(stored, "by"), Some("parent" | "agent")) {
            let from = text_of(stored, "from")
                .or(task.parent_id.as_deref())
                .unwrap_or("the parent");
            format!("Message from {from}: {}", data_frame(from, text))
        } else {
            format!("Message from the owner: {text}")
        };
        owed.messages.push(Piece {
            id,
            text,
            order: stored.seq,
        });
    }
}

#[cfg(test)]
#[path = "notice_messages_tests.rs"]
mod tests;
