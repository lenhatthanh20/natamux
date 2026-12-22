//! `agents.programs` of `.natamux.json`.

use serde_json::json;

use super::*;

fn problem(programs: Value) -> Option<String> {
    let text = json!({ "agents": { "programs": programs } }).to_string();
    parse_text(&text).err()
}

#[test]
fn reads_the_agent_programs_and_writes_them_only_when_set() {
    let none = parse_text("{}").unwrap();
    assert!(none.settings.agents.programs.is_empty());
    assert!(none.json["agents"].get("programs").is_none());

    let set = parse_text(r#"{ "agents": { "programs": { "my-claude": "claude-code" } } }"#);
    let set = set.unwrap();
    assert_eq!(set.settings.agents.programs["my-claude"], "claude-code");
    let written = &set.json["agents"]["programs"];
    assert_eq!(*written, json!({ "my-claude": "claude-code" }));
}

#[test]
fn takes_only_built_in_agents_and_no_shell() {
    for shell in ["zsh", "/bin/bash", "PowerShell", "cmd.exe", " "] {
        let found = problem(json!({ shell: "codex" })).unwrap();
        let expected = format!("agents.programs.{shell}: Not the name of an agent's program");
        assert!(found.contains(&expected), "{found}");
    }
    let unknown = problem(json!({ "my-claude": "claude" })).unwrap();
    assert!(unknown.contains("agents.programs.my-claude: Invalid option"));
    let list = problem(json!(["my-claude"])).unwrap();
    assert!(list.contains("agents.programs: Invalid input: expected object, received array"));
}
