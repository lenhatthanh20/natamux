//! `agents.maxOpenSubtasks` and `agents.maxRunningAgents` of `.natamux.json`.

use serde_json::json;

use super::*;

fn problem(key: &str, value: Value) -> Option<String> {
    let text = json!({ "agents": { key: value } }).to_string();
    parse_text(&text).err()
}

#[test]
fn reads_the_limits_and_writes_them_only_when_set() {
    let none = parse_text("{}").unwrap();
    assert!(none.json["agents"].get("maxOpenSubtasks").is_none());
    assert!(none.json["agents"].get("maxRunningAgents").is_none());

    let text = r#"{ "agents": { "maxOpenSubtasks": 8, "maxRunningAgents": 3 } }"#;
    let set = parse_text(text).unwrap();
    assert_eq!(set.settings.agents.open_subtasks_limit(), 8);
    assert_eq!(set.settings.agents.running_agents_limit(), Some(3));
    assert_eq!(set.json["agents"]["maxOpenSubtasks"], 8);
    assert_eq!(set.json["agents"]["maxRunningAgents"], 3);
}

#[test]
fn refuses_a_limit_out_of_its_range() {
    for good in [1, 20] {
        assert_eq!(problem("maxOpenSubtasks", json!(good)), None);
    }
    let expected = "agents.maxOpenSubtasks: 1 to 20";
    for bad in [0, 21] {
        let found = problem("maxOpenSubtasks", json!(bad)).unwrap();
        assert!(found.contains(expected), "{found}");
    }
    assert_eq!(problem("maxRunningAgents", json!(0)), None);
    let found = problem("maxRunningAgents", json!(101)).unwrap();
    let expected = "agents.maxRunningAgents: 0 (off) or 1 to 100";
    assert!(found.contains(expected), "{found}");
    let found = problem("maxRunningAgents", json!("3")).unwrap();
    let expected = "expected number, received string";
    assert!(found.contains(expected), "{found}");
}
