//! The stages of a task that wait for a free agent slot (`agents.maxRunningAgents`), as the task
//! keeps them for the app and the phone. The log stays the truth; these follow its events.

use serde_json::{Map, Value};

/// The `kind` of the `workspace.warning` that a stage waits for a slot.
pub const AGENT_SLOT: &str = "agent-slot";

/// Follows one event of the task's log: a stage waits from its warning to its next start.
pub fn follow_slot_wait(waiting: &mut Vec<String>, kind: &str, payload: &Map<String, Value>) {
    let text = |key: &str| payload.get(key).and_then(Value::as_str);
    let Some(stage) = text("stage") else {
        return;
    };
    let waits = kind == "workspace.warning" && text("kind") == Some(AGENT_SLOT);
    if waits || kind == "stage.started" {
        waiting.retain(|each| each != stage);
    }
    if waits {
        waiting.push(stage.into());
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_stage_waits_from_its_warning_to_its_start() {
        let mut waiting = Vec::new();
        let mut follow = |kind: &str, payload: Value| {
            let payload = payload.as_object().cloned().unwrap_or_default();
            follow_slot_wait(&mut waiting, kind, &payload);
            waiting.join(" ")
        };
        let slot = |stage: &str| json!({ "kind": "agent-slot", "stage": stage });
        assert_eq!(follow("workspace.warning", slot("build")), "build");
        assert_eq!(follow("workspace.warning", slot("docs")), "build docs");
        // A second warning, as for another agent, is the same wait.
        assert_eq!(follow("workspace.warning", slot("docs")), "build docs");
        let other = json!({ "kind": "work-merged", "stage": "test" });
        assert_eq!(follow("workspace.warning", other), "build docs");
        let started = json!({ "stage": "build" });
        assert_eq!(follow("stage.checked", started.clone()), "build docs");
        assert_eq!(follow("stage.started", started), "docs");
        assert_eq!(follow("stage.started", json!({})), "docs");
    }
}
