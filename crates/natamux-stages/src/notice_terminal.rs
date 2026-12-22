//! Which terminal was recorded for a receiver's lines (docs/design-delegation.md, section 3):
//! the terminal of the agent that made the parent's subtasks, or the terminal a subtask asked
//! from. Pure: the daemon then checks that terminal still fits (`NoticeShells::receiver`).

use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::tasks::task::Task;

use crate::notice_messages::MESSAGED;
use crate::notices::Owed;

/// The key in a subtask's `task.created` payload that names the terminal it was made from.
pub const PARENT_TERMINAL: &str = "parentTerminal";

fn text_in<'a>(stored: &'a StoredEvent, key: &str) -> Option<&'a str> {
    stored.event.payload.get(key)?.as_str()
}

/// The terminal a subtask was made from, as its `task.created` records it.
pub fn parent_terminal(events: &[StoredEvent]) -> Option<&str> {
    events
        .iter()
        .find(|stored| stored.event.kind == "task.created")
        .and_then(|stored| text_in(stored, PARENT_TERMINAL))
}

/// The recorded terminal of a parent: that of its newest open subtask that has one; else of its
/// newest subtask that has one, so the last done line goes to the same agent. `subtasks`: oldest
/// first.
pub fn recorded_terminal_of_parent(subtasks: &[(Task, Vec<StoredEvent>)]) -> Option<String> {
    let newest = |open_only: bool| {
        subtasks
            .iter()
            .rev()
            .filter(|(task, _)| !open_only || !task.state.is_finished())
            .find_map(|(_, events)| parent_terminal(events))
    };
    newest(true).or_else(|| newest(false)).map(String::from)
}

/// The recorded terminal of a subtask: the `terminal` of the `question.asked` of its newest owed
/// answer.
pub fn answer_terminal(events: &[StoredEvent], owed: &Owed) -> Option<String> {
    let newest = owed.answers.iter().max_by_key(|answer| answer.order)?;
    events
        .iter()
        .filter(|stored| stored.event.kind == "question.asked")
        .find(|stored| text_in(stored, "id") == Some(newest.id.as_str()))
        .and_then(|stored| text_in(stored, "terminal"))
        .map(String::from)
}

/// The terminal of the stage that a subtask started last: a message goes to the agent there.
fn stage_terminal(events: &[StoredEvent]) -> Option<String> {
    events
        .iter()
        .rev()
        .filter(|stored| stored.accepted && stored.event.kind == "stage.started")
        .find_map(|stored| text_in(stored, "terminal"))
        .map(String::from)
}

/// The terminal of the agent that a start picked for its prompt: that of the newest owed message
/// that has one. A message of `task tell` has none.
fn message_terminal(events: &[StoredEvent], owed: &Owed) -> Option<String> {
    let is_owed = |seq: u64| owed.messages.iter().any(|message| message.order == seq);
    events
        .iter()
        .rev()
        .filter(|stored| stored.event.kind == MESSAGED && is_owed(stored.seq))
        .find_map(|stored| text_in(stored, "terminal"))
        .map(String::from)
}

/// The recorded terminal of a receiver with lines `owed`: a subtask's answers go back to the
/// asking agent, its messages to the agent they name, else to the one at work, and all a parent is
/// owed to the agent that made the subtasks.
pub fn recorded_terminal(
    events: &[StoredEvent],
    subtasks: &[(Task, Vec<StoredEvent>)],
    owed: &Owed,
) -> Option<String> {
    if subtasks.is_empty() && !owed.answers.is_empty() {
        return answer_terminal(events, owed);
    }
    if !owed.messages.is_empty() {
        return message_terminal(events, owed).or_else(|| stage_terminal(events));
    }
    recorded_terminal_of_parent(subtasks)
}

#[cfg(test)]
#[path = "notice_terminal_tests.rs"]
mod tests;
