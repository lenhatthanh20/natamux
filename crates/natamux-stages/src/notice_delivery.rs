//! Which typed lines a receiver took (docs/design-delegation.md, 3.8). A `notice.unconfirmed`
//! means that the agent told of no turn after the `notice.typed` before it. What such a line said
//! is still owed, until it went in `MOST_TRIES` times. Pure: read from the event log.

use std::collections::{HashMap, HashSet};

use natamux_proto::events::task_event::{StoredEvent, TaskEvent};
use serde_json::{Map, Value};

pub const NOTICE_TYPED: &str = "notice.typed";
pub const NOTICE_UNCONFIRMED: &str = "notice.unconfirmed";
pub const NOTICE_HELD: &str = "notice.held";

/// A line goes in once, and once more when no turn started.
const MOST_TRIES: usize = 2;

/// A subtask state and its mark: the `seq` of its newest accepted event that is not record-only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    pub state: String,
    pub mark: u64,
    /// Done with an open pull request: the parent is owed one more line when it merges.
    pub pr_open: bool,
    /// The turn a stall notice told the parent about (`notice_stalls`).
    pub stalled: Option<u64>,
}

fn pair_in(payload: &Value) -> Option<Pair> {
    Some(Pair {
        state: payload.get("state")?.as_str()?.into(),
        mark: payload.get("mark")?.as_u64()?,
        pr_open: payload.get("prOpen").and_then(Value::as_bool) == Some(true),
        stalled: payload.get("stalled").and_then(Value::as_u64),
    })
}

/// The payload of a `notice.typed`, and whether the agent did not take the line.
struct Line<'a> {
    payload: &'a Map<String, Value>,
    lost: bool,
}

/// The `notice.typed` events of a log, newest first.
pub struct Lines<'a>(Vec<Line<'a>>);

impl Line<'_> {
    fn pair(&self, subtask_id: &str) -> Option<Pair> {
        pair_in(self.payload.get("subtasks")?.get(subtask_id)?)
    }

    /// How much of `MOST_TRIES` the line used up: all of it when the agent took it.
    fn tries(&self) -> usize {
        if self.lost { 1 } else { MOST_TRIES }
    }
}

impl<'a> Lines<'a> {
    pub fn of(events: &'a [StoredEvent]) -> Lines<'a> {
        let mut lines = Vec::new();
        let mut lost = false;
        for stored in events.iter().rev() {
            match stored.event.kind.as_str() {
                NOTICE_UNCONFIRMED => lost = true,
                NOTICE_TYPED => {
                    let payload = &stored.event.payload;
                    lines.push(Line { payload, lost });
                    lost = false;
                }
                _ => {}
            }
        }
        Lines(lines)
    }

    /// The ids listed under `name` that are not owed any more.
    pub fn listed(&self, name: &str) -> HashSet<String> {
        let mut tries: HashMap<&str, usize> = HashMap::new();
        for line in &self.0 {
            let ids = line.payload.get(name).and_then(Value::as_array);
            for id in ids.into_iter().flatten().filter_map(Value::as_str) {
                *tries.entry(id).or_default() += line.tries();
            }
        }
        tries
            .into_iter()
            .filter(|(_, tries)| *tries >= MOST_TRIES)
            .map(|(id, _)| id.to_string())
            .collect()
    }

    /// The pair of a subtask that the receiver was told last. Every line lists all subtasks, so
    /// the newest line it took decides, or a newer pair that went in `MOST_TRIES` times.
    pub fn last_pair(&self, subtask_id: &str) -> Option<Pair> {
        let mut lost: Vec<Pair> = Vec::new();
        for line in &self.0 {
            let pair = line.pair(subtask_id);
            if !line.lost {
                return pair;
            }
            let Some(pair) = pair else {
                continue;
            };
            lost.push(pair.clone());
            if lost.iter().filter(|each| **each == pair).count() >= MOST_TRIES {
                return Some(pair);
            }
        }
        None
    }

    /// Whether the stall notice of this turn is not owed any more. Counted by turn, as the mark of
    /// the subtask may move in it. A line lists the turn only when it said it, or a line before
    /// it told it.
    pub fn stall_told(&self, subtask_id: &str, turn: u64) -> bool {
        let said = self.0.iter().filter(|line| {
            let pair = line.pair(subtask_id);
            pair.is_some_and(|pair| pair.stalled == Some(turn))
        });
        said.map(Line::tries).sum::<usize>() >= MOST_TRIES
    }
}

/// The log as it is once the newest line counts as not taken, to see what is owed then.
pub fn with_line_lost(mut events: Vec<StoredEvent>) -> Vec<StoredEvent> {
    events.push(StoredEvent {
        seq: 0,
        accepted: true,
        event: TaskEvent {
            task_id: String::new(),
            source: "system".into(),
            kind: NOTICE_UNCONFIRMED.into(),
            at: String::new(),
            payload: Map::new(),
        },
    });
    events
}

/// Whether the log already says that what is owed now waits for this reason: once per line.
pub fn hold_is_told(events: &[StoredEvent], reason: &str) -> bool {
    events
        .iter()
        .rev()
        .take_while(|stored| stored.event.kind != NOTICE_TYPED)
        .filter(|stored| stored.event.kind == NOTICE_HELD)
        .any(|stored| stored.event.payload.get("reason").and_then(Value::as_str) == Some(reason))
}

#[cfg(test)]
#[path = "notice_delivery_tests.rs"]
mod tests;
