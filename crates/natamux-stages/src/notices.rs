//! What a receiver task is owed by the typing queue, when to type it, and the line it gets
//! (docs/design-delegation.md, sections 3.1, 3.2, 3.4, 3.5). Pure: everything is derived from the
//! tasks and their event logs each time, nothing is kept.

use std::collections::BTreeMap;

use natamux_core::tasks::dependencies::stuck_note;
use natamux_proto::events::task_event::{
    RECORD_ONLY_EVENT_TYPES, StoredEvent, WaitReason, wait_reason,
};
use natamux_proto::stages::capabilities::stage_name_of_id;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::terminals::text::plain_text;
use serde_json::{Value, json};

use crate::data_frame::data_frame;
use crate::notice_delivery::Lines;
use crate::notice_pieces::{
    asked_text, cancelled_by_parent, cut, cut_by_restart, failed_text, of_kind, owner_answers,
    passed_on, text_of, waits_for_passed_on,
};
use crate::subtasks_section::{pr_name, pr_note};

pub use crate::notice_delivery::{NOTICE_TYPED, Pair};

const JOINER: &str = " | ";

/// One piece of the line: a notice (its subtask id), a question or an answer (its question id),
/// or a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub id: String,
    pub text: String,
    /// Notices: the mark. The others: the seq of their event.
    pub order: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Owed {
    pub notices: Vec<Piece>,
    pub questions: Vec<Piece>,
    pub answers: Vec<Piece>,
    pub messages: Vec<Piece>,
    /// The current pair of every subtask, for the next `notice.typed`.
    pub pairs: BTreeMap<String, Pair>,
}

impl Owed {
    pub fn is_empty(&self) -> bool {
        self.notices.is_empty()
            && self.questions.is_empty()
            && self.answers.is_empty()
            && self.messages.is_empty()
    }

    pub fn extend(&mut self, other: Owed) {
        self.notices.extend(other.notices);
        self.questions.extend(other.questions);
        self.answers.extend(other.answers);
        self.messages.extend(other.messages);
        self.pairs.extend(other.pairs);
    }

    /// Whether the line of a `notice.typed` payload said a piece of this, as it is now.
    pub fn was_in(&self, line: &serde_json::Map<String, Value>) -> bool {
        let lists = |name: &str, pieces: &[Piece]| {
            let listed = line.get(name).and_then(Value::as_array);
            let mut listed = listed.into_iter().flatten();
            listed.any(|id| pieces.iter().any(|piece| id == piece.id.as_str()))
        };
        // A line lists the pair of every subtask: one that moved since has another pair. A stall
        // notice is about a turn, and the mark may move in it.
        let now = pairs_value(&self.pairs);
        let told = |piece: &Piece| {
            let then = line.get("subtasks").and_then(|then| then.get(&piece.id));
            let now = now.get(&piece.id);
            let turn = |pair: Option<&Value>| pair?.get("stalled").cloned();
            then == now || (turn(now).is_some() && turn(then) == turn(now))
        };
        self.notices.iter().any(told)
            || lists("questions", &self.questions)
            || lists("answers", &self.answers)
            || lists("messages", &self.messages)
    }
}

/// Whether an agent is in the receiver's main terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentHere {
    Running,
    Paused,
    /// The main shell waits to come back with its agent after a daemon restart: hold, as its
    /// first hook event tries again.
    Waiting,
    None,
}

/// Where the receiver's main agent is. `paused` wins over `comes_back`: a paused shell also
/// waits in the restore list with its agent, and only a wake brings it back.
pub fn agent_here(paused: bool, comes_back: bool, runs: bool, loading: bool) -> AgentHere {
    if paused {
        AgentHere::Paused
    } else if comes_back || (runs && loading) {
        AgentHere::Waiting
    } else if runs {
        AgentHere::Running
    } else {
        AgentHere::None
    }
}

/// What a try does with an owed line (3.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Paste,
    Wake,
    /// Record `how: "none"`: the line shows in the activity list only.
    Record,
    Hold,
}

impl Act {
    pub fn how(self) -> Option<&'static str> {
        match self {
            Act::Paste => Some("paste"),
            Act::Wake => Some("wake"),
            Act::Record => Some("none"),
            Act::Hold => None,
        }
    }
}

/// The 3.2 table. `answer_waited_for`: an owed answer is the one the receiver waits for in
/// `needs-input`.
pub fn decide(state: TaskState, agent: AgentHere, answer_waited_for: bool) -> Act {
    let typed = match agent {
        AgentHere::Running => Act::Paste,
        AgentHere::Paused => Act::Wake,
        AgentHere::Waiting => Act::Hold,
        AgentHere::None => Act::Record,
    };
    match state {
        TaskState::Done | TaskState::Cancelled => Act::Record,
        TaskState::Idle => typed,
        TaskState::NeedsInput if agent == AgentHere::None || answer_waited_for => typed,
        _ => Act::Hold,
    }
}

pub fn mark_of(events: &[StoredEvent]) -> u64 {
    events
        .iter()
        .filter(|stored| {
            stored.accepted && !RECORD_ONLY_EVENT_TYPES.contains(&stored.event.kind.as_str())
        })
        .map(|stored| stored.seq)
        .max()
        .unwrap_or(0)
}

fn pair_of(task: &Task, events: &[StoredEvent]) -> Pair {
    Pair {
        state: task.state.name().into(),
        mark: mark_of(events),
        pr_open: task.state == TaskState::Done && task.has_open_pull_request(),
        stalled: None,
    }
}

/// A notice is owed in these states only.
fn told(state: TaskState) -> bool {
    matches!(
        state,
        TaskState::Done | TaskState::Failed | TaskState::Cancelled | TaskState::NeedsInput
    )
}

/// Notices, questions, and the owner's answers to questions, owed to a parent (3.1). `subtasks`:
/// each with its log, oldest first.
pub fn owed_for_parent(
    parent_events: &[StoredEvent],
    subtasks: &[(Task, Vec<StoredEvent>)],
) -> Owed {
    let lines = Lines::of(parent_events);
    let seen_questions = lines.listed("questions");
    let seen_answers = lines.listed("answers");
    let mut owed = Owed::default();
    for (task, events) in subtasks {
        let pair = pair_of(task, events);
        let last = lines.last_pair(&task.id);
        let same = |last: &Pair| last.state == pair.state && last.mark == pair.mark;
        let known = last.as_ref().is_some_and(same)
            || (task.state == TaskState::Cancelled && cancelled_by_parent(events))
            || (task.state == TaskState::NeedsInput
                && (cut_by_restart(task, events) || waits_for_passed_on(task, events)));
        let text = if told(task.state) && !known {
            Some(with_stuck(notice_text(task, events), task, subtasks))
        } else if last.is_some_and(|last| last.pr_open) {
            merged_text(task)
        } else {
            None
        };
        if let Some(text) = text {
            owed.notices.push(Piece {
                id: task.id.clone(),
                text,
                order: pair.mark,
            });
        }
        owed.pairs.insert(task.id.clone(), pair);
        for (id, stored) in open_questions(events) {
            if !seen_questions.contains(&id) && !passed_on(events, &id) {
                let question = text_of(stored, "message").unwrap_or_default();
                owed.questions.push(Piece {
                    text: question_text(&task.id, &id, question),
                    id,
                    order: stored.seq,
                });
            }
        }
        let answers = owner_answers(&task.id, events);
        owed.answers
            .extend(answers.filter(|piece| !seen_answers.contains(&piece.id)));
    }
    owed
}

/// The line of a cancelled subtask also names the siblings that depend on it.
fn with_stuck(line: String, task: &Task, subtasks: &[(Task, Vec<StoredEvent>)]) -> String {
    let siblings = subtasks.iter().map(|(other, _)| other);
    match stuck_note(&task.id, siblings).filter(|_| task.state == TaskState::Cancelled) {
        Some(note) => format!("{line} {note}"),
        None => line,
    }
}

/// Answers owed to a subtask (3.1): `by: "parent"` or `"owner"`, not listed in its own
/// `notice.typed`, and not typed already by the phone reply that gave it.
pub fn owed_for_subtask(subtask: &Task, events: &[StoredEvent]) -> Owed {
    let seen = Lines::of(events).listed("answers");
    let mut owed = Owed::default();
    for stored in of_kind(events, "question.answered") {
        let (Some(id), Some(by)) = (text_of(stored, "id"), text_of(stored, "by")) else {
            continue;
        };
        let typed = stored.event.payload.contains_key("typed");
        if typed || seen.contains(id) || !matches!(by, "parent" | "owner") {
            continue;
        }
        let who = match by {
            "owner" => "the owner",
            _ => text_of(stored, "from")
                .or(subtask.parent_id.as_deref())
                .unwrap_or("the parent"),
        };
        let answer = text_of(stored, "answer").unwrap_or_default();
        // The owner's answer is no other agent's text.
        let answer = match by {
            "owner" => answer.to_string(),
            _ => data_frame(who, answer),
        };
        owed.answers.push(Piece {
            id: id.into(),
            text: answer_text(id, who, &answer),
            order: stored.seq,
        });
    }
    owed
}

/// The questions to the parent in a subtask's log with no answer that closes them, by id.
pub(crate) fn open_questions(events: &[StoredEvent]) -> Vec<(String, &StoredEvent)> {
    of_kind(events, "question.asked")
        .filter(|stored| text_of(stored, "to") == Some("parent"))
        .filter_map(|stored| Some((text_of(stored, "id")?.to_string(), stored)))
        .filter(|(id, _)| !answered(events, id))
        .collect()
}

fn answered(events: &[StoredEvent], id: &str) -> bool {
    of_kind(events, "question.answered")
        .filter(|stored| text_of(stored, "id") == Some(id))
        .any(|stored| {
            text_of(stored, "by") != Some("terminal") || closed_by_terminal(events, id, stored.seq)
        })
}

/// 5.4: an answer typed in the terminal closes a question only when it was escalated and the
/// `needs-input` for it ended by an accepted `agent.resumed`.
fn closed_by_terminal(events: &[StoredEvent], id: &str, answered_seq: u64) -> bool {
    let mut escalations = of_kind(events, "question.escalated");
    let escalated = escalations.any(|stored| text_of(stored, "id") == Some(id));
    let resumed = of_kind(events, "agent.resumed")
        .filter(|stored| stored.accepted && stored.seq < answered_seq)
        .last();
    let Some(resumed) = resumed else {
        return false;
    };
    let asked = of_kind(events, "agent.asked")
        .filter(|stored| stored.accepted && stored.seq < resumed.seq)
        .last();
    escalated && asked.is_some_and(|asked| text_of(asked, "questionId") == Some(id))
}

/// The `needs-input` exception of 3.2: the receiver's newest accepted `agent.asked` waits for one
/// of the owed answers. A refused one (an escalation while the subtask waits for something else)
/// made nothing wait.
pub fn answer_waited_for(events: &[StoredEvent], owed: &Owed) -> bool {
    of_kind(events, "agent.asked")
        .filter(|stored| stored.accepted)
        .last()
        .and_then(|asked| text_of(asked, "questionId"))
        .is_some_and(|id| owed.answers.iter().any(|answer| answer.id == id))
}

/// The first reason of a failed check: the daemon's line, then the output of the check command,
/// which runs the subtask's own code. The reason of a failed CI run has a workflow name, from a
/// file on the subtask's own branch.
fn check_reason(id: &str, reason: &str) -> String {
    let reason = cut(reason);
    if let Some(run) = reason.strip_prefix("CI ") {
        return format!("CI {}", data_frame(id, run));
    }
    match reason.split_once('\n') {
        Some((line, output)) => format!("{line} {}", data_frame(id, output)),
        None => reason,
    }
}

/// The notice line of a subtask in one of the four states (3.5); empty in any other.
pub fn notice_text(task: &Task, events: &[StoredEvent]) -> String {
    let id = &task.id;
    let stage = stage_name_of_id(&task.stage);
    let show = format!("Run natamux task show {id}.");
    match task.state {
        TaskState::Done => {
            let summary = of_kind(events, "task.summarized")
                .last()
                .and_then(|stored| text_of(stored, "summary"))
                .map(cut)
                .filter(|summary| !summary.is_empty())
                .map_or(String::new(), |summary| {
                    format!("{} ", data_frame(id, &summary))
                });
            format!("Subtask {id} done{}. {summary}{show}", pr_note(task))
        }
        TaskState::Failed => failed_text(task, events),
        TaskState::Cancelled => format!("Subtask {id} cancelled. {show}"),
        TaskState::NeedsInput => {
            let waiting = task.lanes_in_its_state();
            let question = events
                .iter()
                .rev()
                .filter(|stored| stored.event.is_about(&waiting))
                .find_map(|stored| asked_text(id, stored));
            let what = match wait_reason(Some(events), &waiting) {
                WaitReason::CheckFailed { reasons } => match reasons.first() {
                    Some(first) => format!("checks failed twice ({})", check_reason(id, first)),
                    None => "checks failed twice".into(),
                },
                _ => question.unwrap_or_else(|| "a question".into()),
            };
            format!("Subtask {id} waits for the owner at {stage}: {what}.")
        }
        _ => String::new(),
    }
}

/// The line of a done subtask whose pull request merged after the parent read that it was open.
/// None: not merged.
fn merged_text(task: &Task) -> Option<String> {
    let merged = task.pr_status.as_ref()?.state == "merged";
    merged.then(|| {
        format!(
            "Subtask {}: {} is merged. Pull your branch to get its work.",
            task.id,
            pr_name(task)
        )
    })
}

pub fn question_text(subtask_id: &str, question_id: &str, question: &str) -> String {
    let question = data_frame(subtask_id, question);
    format!(
        "Subtask {subtask_id} asks you ({question_id}): {question} Answer with natamux reply \
         {question_id} '<answer>'."
    )
}

/// `who`: the parent id or `the owner`. `answer`: in the data frame when it is the parent's.
pub fn answer_text(question_id: &str, who: &str, answer: &str) -> String {
    format!("Answer to {question_id} from {who}: {answer}")
}

/// The one line (3.4): notices (oldest mark first), questions, answers, messages, joined by ` | `,
/// with no escapes and no line breaks.
pub fn fold(owed: &Owed) -> String {
    let mut notices: Vec<&Piece> = owed.notices.iter().collect();
    notices.sort_by_key(|piece| piece.order);
    let pieces: Vec<&str> = notices
        .into_iter()
        .chain(&owed.questions)
        .chain(&owed.answers)
        .chain(&owed.messages)
        .map(|piece| piece.text.as_str())
        .collect();
    let line = pieces
        .join(JOINER)
        .replace("\r\n", " ")
        .replace(['\r', '\n'], " ");
    plain_text(&line)
}

fn pairs_value(pairs: &BTreeMap<String, Pair>) -> Value {
    let map: serde_json::Map<String, Value> = pairs
        .iter()
        .map(|(id, pair)| {
            let mut value = json!({ "state": pair.state, "mark": pair.mark });
            if pair.pr_open {
                value["prOpen"] = json!(true);
            }
            if let Some(turn) = pair.stalled {
                value["stalled"] = json!(turn);
            }
            (id.clone(), value)
        })
        .collect();
    Value::Object(map)
}

fn ids(pieces: &[Piece]) -> Vec<&str> {
    pieces.iter().map(|piece| piece.id.as_str()).collect()
}

/// The payload of the `notice.typed` that records `owed`, typed or not as `how` says.
pub fn typed_payload(owed: &Owed, how: &str) -> Value {
    let mut payload = json!({
        "subtasks": pairs_value(&owed.pairs),
        "questions": ids(&owed.questions),
        "answers": ids(&owed.answers),
        "text": fold(owed),
        "how": how,
    });
    if !owed.messages.is_empty() {
        payload["messages"] = json!(ids(&owed.messages));
    }
    payload
}

/// The first-start record of a parent (3.6): every subtask's current pair, every old question to
/// the parent as seen, nothing typed.
pub fn baseline_payload(subtasks: &[(Task, Vec<StoredEvent>)]) -> Value {
    let mut pairs = BTreeMap::new();
    let mut questions = Vec::new();
    for (task, events) in subtasks {
        pairs.insert(task.id.clone(), pair_of(task, events));
        questions.extend(
            of_kind(events, "question.asked")
                .filter(|stored| text_of(stored, "to") == Some("parent"))
                .filter_map(|stored| text_of(stored, "id")),
        );
    }
    json!({
        "subtasks": pairs_value(&pairs),
        "questions": questions,
        "answers": [],
        "text": "",
        "how": "baseline",
    })
}

#[cfg(test)]
#[path = "notices_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "notices_text_tests.rs"]
mod text_tests;
