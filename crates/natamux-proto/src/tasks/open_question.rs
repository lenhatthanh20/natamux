//! The questions of a subtask to its parent that have no answer yet, as the task keeps them for
//! the app and the phone. The log stays the truth; these follow its `question.*` events.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct OpenQuestion {
    pub id: String,
    pub message: String,
    /// When it was asked, ISO 8601 in UTC.
    pub at: String,
}

/// The answer of `POST /tasks/:id/answers`. Not `answered`: another answer came first, from `by`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct AnsweredQuestion {
    pub answered: bool,
    pub by: String,
}

/// Follows one event of the task's log: a question opens at its `question.asked` and closes at
/// its first `question.answered`, whoever answered.
pub fn follow_question(
    open: &mut Vec<OpenQuestion>,
    kind: &str,
    payload: &Map<String, Value>,
    at: &str,
) {
    let text = |key: &str| payload.get(key).and_then(Value::as_str);
    let Some(id) = text("id") else {
        return;
    };
    match kind {
        "question.asked" => open.push(OpenQuestion {
            id: id.into(),
            message: text("message").unwrap_or_default().into(),
            at: at.into(),
        }),
        "question.answered" => open.retain(|question| question.id != id),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_question_is_open_from_its_ask_to_its_answer() {
        let mut open = Vec::new();
        let mut follow = |kind: &str, payload: Value| {
            let payload = payload.as_object().cloned().unwrap_or_default();
            follow_question(&mut open, kind, &payload, "t1");
            let ids: Vec<&str> = open.iter().map(|question| question.id.as_str()).collect();
            ids.join(" ")
        };
        let ask = |id: &str| json!({ "id": id, "to": "parent", "message": "Keep it?" });
        assert_eq!(follow("question.asked", ask("T-2/q1")), "T-2/q1");
        assert_eq!(follow("question.asked", ask("T-2/q2")), "T-2/q1 T-2/q2");
        // The owner may answer it too, but it still waits.
        let id = json!({ "id": "T-2/q1" });
        assert_eq!(follow("question.escalated", id.clone()), "T-2/q1 T-2/q2");
        assert_eq!(follow("question.answered", id), "T-2/q2");
        assert_eq!(follow("question.answered", json!({})), "T-2/q2");
        assert_eq!(open[0].message, "Keep it?");
        assert_eq!(open[0].at, "t1");
    }
}
