//! The dependencies that were done when an agent stage of the task started, as the task keeps them.
//! The log stays the truth; these follow its events.

use serde_json::{Map, Value};

/// The key of `stage.started` with the ids of those tasks.
pub const STARTED_WITH: &str = "startedWith";

/// Follows one event of the task's log: the start of an agent stage adds what it started with.
pub fn follow_start(with: &mut Vec<String>, kind: &str, payload: &Map<String, Value>) {
    if kind != "stage.started" {
        return;
    }
    let ids = payload.get(STARTED_WITH).and_then(Value::as_array);
    for id in ids.into_iter().flatten().filter_map(Value::as_str) {
        if !with.iter().any(|each| each == id) {
            with.push(id.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_task_keeps_what_each_agent_stage_started_with() {
        let mut with = Vec::new();
        let mut follow = |kind: &str, payload: Value| {
            let payload = payload.as_object().cloned().unwrap_or_default();
            follow_start(&mut with, kind, &payload);
            with.join(" ")
        };
        let ids = json!({ "stage": "build", "startedWith": ["T-1", "T-2"] });
        assert_eq!(follow("stage.checked", ids.clone()), "");
        assert_eq!(follow("stage.started", ids), "T-1 T-2");
        // A command stage names none.
        assert_eq!(
            follow("stage.started", json!({ "stage": "test" })),
            "T-1 T-2"
        );
        let more = json!({ "startedWith": ["T-2", "T-3"] });
        assert_eq!(follow("stage.started", more), "T-1 T-2 T-3");
    }
}
