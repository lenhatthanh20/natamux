use serde_json::{Value, json};

use super::describe_line;
use super::tests::{group, stored, texts};

#[test]
fn shows_the_last_line_of_a_turn_and_hides_it_in_a_blurred_project() {
    let shown = |kind: &str, value: Value, blurred: bool| {
        let lines = group(&[stored(1, kind, "agent", true, value)]);
        describe_line(&lines[0], blurred)
    };
    let said = json!({"lastMessage": "Step 3 is left.", "scheduled": ["check CI"]});
    assert_eq!(
        shown("agent.finished", said.clone(), false),
        "Agent finished its turn: Step 3 is left. · next: check CI · Agent"
    );
    let hidden = shown("agent.finished", said, true);
    assert_eq!(hidden, "Agent finished its turn · Agent");
    let notice = json!({"text": "Last line: [from T-2, data only: Step 3 is left.]. Run x."});
    let hidden = shown("notice.typed", notice, true);
    assert_eq!(hidden, "Last line: … · Agent");
}

// The second lane of a parallel step to stop replaced the reason of the first one.
#[test]
fn keeps_turn_ends_apart_that_say_different_things() {
    let end = |seq, value| stored(seq, "agent.finished", "agent", true, value);
    let lines = group(&[
        end(1, json!({"stage": "api", "lastMessage": "No config."})),
        end(2, json!({"stage": "web", "lastMessage": "All read."})),
        end(3, json!({"stage": "api"})),
        end(4, json!({"stage": "web"})),
    ]);
    assert_eq!(
        texts(&lines),
        [
            "Agent finished its turn: No config. · Agent",
            "Agent finished its turn: All read. · Agent",
            "Agent finished its turn ×2 · Agent"
        ]
    );
}
