//! The rules of `projectSettingsSchema` outside `stages`, as the daemon words
//! them: `<path>: <message>`, joined by "; ".
//! The rules of `stages` are in `stages/pipeline_rules.rs`.

use std::ops::RangeInclusive;

use serde_json::{Map, Value};

use super::agent_settings::{
    ASK_PARENT_MINUTES, OPEN_SUBTASKS, PAUSE_IDLE_MINUTES, RUNNING_AGENTS, SUBTASK_STALL_MINUTES,
};
use crate::agents::start::LAUNCHABLE_AGENTS;
use crate::terminals::list::SHELL_PROGRAMS;

/// The first problem line of the settings in `raw` that is not about `stages`, or None.
pub fn other_settings_problem(raw: &Map<String, Value>) -> Option<String> {
    let mut found = Vec::new();
    if let Some(context) = object(raw.get("context"), "context", &mut found) {
        sources(context.get("sources"), &mut found);
    }
    if let Some(tracker) = object(raw.get("tracker"), "tracker", &mut found) {
        one_of(
            tracker.get("type"),
            "tracker.type",
            &["github", "none"],
            &mut found,
        );
        let when = ["never", "manual", "on-spec-approved", "on-pr"];
        one_of(
            tracker.get("createIssue"),
            "tracker.createIssue",
            &when,
            &mut found,
        );
        flag(tracker.get("linkInPr"), "tracker.linkInPr", &mut found);
    }
    if let Some(agents) = object(raw.get("agents"), "agents", &mut found) {
        let path = "agents.permissionMode";
        one_of(
            agents.get("permissionMode"),
            path,
            &["auto", "ask"],
            &mut found,
        );
        count(
            agents.get("maxSendBacks"),
            "agents.maxSendBacks",
            &mut found,
        );
        for (key, range) in [
            ("pauseIdleAfterMinutes", (PAUSE_IDLE_MINUTES, true)),
            ("askParentMinutes", (ASK_PARENT_MINUTES, false)),
            ("subtaskIdleMinutes", (SUBTASK_STALL_MINUTES, true)),
            ("subtaskQuietMinutes", (SUBTASK_STALL_MINUTES, true)),
            ("maxOpenSubtasks", (OPEN_SUBTASKS, false)),
            ("maxRunningAgents", (RUNNING_AGENTS, true)),
        ] {
            let path = format!("agents.{key}");
            in_range(agents.get(key), &path, range, &mut found);
        }
        flag(
            agents.get("waitForMergedSubtasks"),
            "agents.waitForMergedSubtasks",
            &mut found,
        );
        flag(
            agents.get("subtaskReviewNotice"),
            "agents.subtaskReviewNotice",
            &mut found,
        );
        agent_programs(agents.get("programs"), &mut found);
    }
    if let Some(git) = object(raw.get("git"), "git", &mut found) {
        branch_name(git.get("branchName"), &mut found);
    }
    (!found.is_empty()).then(|| found.join("; "))
}

/// The most characters of `git.branchName` and of a branch name: git has 255 bytes for a ref name
/// on most file systems.
pub const MAX_BRANCH_LENGTH: usize = 255;

/// The problem of a `git.branchName` text, worded without its path, or None.
pub fn branch_name_problem(pattern: &str) -> Option<String> {
    let length = pattern.trim().encode_utf16().count();
    if length == 0 {
        return Some("Too small: expected string to have >=1 characters".into());
    }
    if let Some(unknown) = unknown_placeholder(pattern) {
        return Some(format!("Unknown placeholder {unknown}"));
    }
    (length > MAX_BRANCH_LENGTH).then(|| "Too long".into())
}

/// The first `{...}` in `pattern` that is not `{project}`, `{id}` or `{slug}`.
pub fn unknown_placeholder(pattern: &str) -> Option<&str> {
    let mut rest = pattern;
    while let Some(start) = rest.find('{') {
        let len = rest[start..].find('}')?;
        let found = &rest[start..start + len + 1];
        if !["{project}", "{id}", "{slug}"].contains(&found) {
            return Some(found);
        }
        rest = &rest[start + len + 1..];
    }
    None
}

fn branch_name(value: Option<&Value>, found: &mut Vec<String>) {
    let path = "git.branchName";
    match value {
        None => {}
        Some(Value::String(pattern)) => {
            if let Some(problem) = branch_name_problem(pattern) {
                found.push(format!("{path}: {problem}"));
            }
        }
        other => found.push(wrong_type_of(path, "string", other)),
    }
}

/// `z.boolean().optional()`.
fn flag(value: Option<&Value>, path: &str, found: &mut Vec<String>) {
    match value {
        None | Some(Value::Bool(_)) => {}
        Some(other) => found.push(wrong_type(path, "boolean", other)),
    }
}

/// `z.number().int().min(0).optional()`. shortcut: zod takes `2.0` as an int; this refuses it,
/// as serde cannot read it into a count.
fn count(value: Option<&Value>, path: &str, found: &mut Vec<String>) {
    match value {
        None => {}
        Some(Value::Number(number)) if number.is_u64() => {}
        Some(Value::Number(number)) if number.as_f64().is_some_and(|n| n < 0.0) => {
            found.push(format!("{path}: Too small: expected number to be >=0"));
        }
        Some(Value::Number(_)) => {
            found.push(format!(
                "{path}: Invalid input: expected int, received number"
            ));
        }
        Some(other) => found.push(wrong_type(path, "number", other)),
    }
}

/// A whole number in `range`, or 0 (off) when `off` is given.
fn in_range(
    value: Option<&Value>,
    path: &str,
    (range, off): (RangeInclusive<u64>, bool),
    found: &mut Vec<String>,
) {
    let before = found.len();
    count(value, path, found);
    let allowed = |number: u64| range.contains(&number) || (off && number == 0);
    if found.len() == before
        && let Some(number) = value.and_then(Value::as_u64)
        && !allowed(number)
    {
        let zero = if off { "0 (off) or " } else { "" };
        let (first, last) = (range.start(), range.end());
        found.push(format!("{path}: {zero}{first} to {last}"));
    }
}

/// `agents.programs`: program names, each with the id of a built-in agent. A shell is refused: a
/// line typed to an "agent" there would run as a command.
fn agent_programs(value: Option<&Value>, found: &mut Vec<String>) {
    let path = "agents.programs";
    for (name, agent) in object(value, path, found).into_iter().flatten() {
        let path = format!("{path}.{name}");
        let base = name.trim().rsplit(['/', '\\']).next().unwrap_or("");
        let base = base.to_lowercase();
        let stem = base.trim_end_matches(".exe");
        let mut shells = SHELL_PROGRAMS.iter();
        if stem.is_empty() || shells.any(|shell| shell.trim_end_matches(".exe") == stem) {
            found.push(format!("{path}: Not the name of an agent's program"));
        }
        one_of(Some(agent), &path, &LAUNCHABLE_AGENTS, found);
    }
}

fn kind_of(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(Value::Null) => "null",
        Some(Value::Bool(_)) => "boolean",
        Some(Value::Number(_)) => "number",
        Some(Value::String(_)) => "string",
        Some(Value::Array(_)) => "array",
        Some(Value::Object(_)) => "object",
    }
}

fn wrong_type(path: &str, expected: &str, value: &Value) -> String {
    let received = kind_of(Some(value));
    format!("{path}: Invalid input: expected {expected}, received {received}")
}

/// A field with a default: left out is fine, anything but an object is not.
fn object<'a>(
    value: Option<&'a Value>,
    path: &str,
    found: &mut Vec<String>,
) -> Option<&'a Map<String, Value>> {
    match value {
        None => None,
        Some(Value::Object(map)) => Some(map),
        Some(other) => {
            found.push(wrong_type(path, "object", other));
            None
        }
    }
}

fn one_of(value: Option<&Value>, path: &str, options: &[&str], found: &mut Vec<String>) {
    let Some(value) = value else {
        return;
    };
    if !value.as_str().is_some_and(|text| options.contains(&text)) {
        let list = options
            .iter()
            .map(|option| format!("\"{option}\""))
            .collect::<Vec<_>>()
            .join("|");
        found.push(format!("{path}: Invalid option: expected one of {list}"));
    }
}

fn sources(value: Option<&Value>, found: &mut Vec<String>) {
    let list = match value {
        None => return,
        Some(Value::Array(list)) => list,
        Some(other) => {
            found.push(wrong_type("context.sources", "array", other));
            return;
        }
    };
    for (index, source) in list.iter().enumerate() {
        let path = format!("context.sources.{index}");
        let Value::Object(map) = source else {
            found.push(wrong_type(&path, "object", source));
            continue;
        };
        match map.get("type").and_then(Value::as_str) {
            Some("manual" | "github-issue") => {}
            Some("skill") => {
                text(map.get("name"), &format!("{path}.name"), Some(60), found);
                text(map.get("skill"), &format!("{path}.skill"), None, found);
                agent(map.get("agent"), &path, found);
            }
            Some("mcp") => {
                text(map.get("name"), &format!("{path}.name"), Some(60), found);
                text(map.get("prompt"), &format!("{path}.prompt"), None, found);
                agent(map.get("agent"), &path, found);
            }
            _ => found.push(format!("{path}.type: Invalid input")),
        }
    }
    if list.is_empty() {
        found.push("context.sources: Give at least one context source".into());
    }
}

/// `z.string().trim().min(1)`, with `.max(limit)` when there is one: required.
fn text(value: Option<&Value>, path: &str, limit: Option<usize>, found: &mut Vec<String>) {
    let Some(Value::String(text)) = value else {
        found.push(wrong_type_of(path, "string", value));
        return;
    };
    let length = text.trim().encode_utf16().count();
    if length == 0 {
        found.push(format!(
            "{path}: Too small: expected string to have >=1 characters"
        ));
    } else if limit.is_some_and(|limit| length > limit) {
        let limit = limit.unwrap_or_default();
        found.push(format!(
            "{path}: Too big: expected string to have <={limit} characters"
        ));
    }
}

fn wrong_type_of(path: &str, expected: &str, value: Option<&Value>) -> String {
    let received = kind_of(value);
    format!("{path}: Invalid input: expected {expected}, received {received}")
}

/// `z.string().min(1).optional()`: the agent of a source.
fn agent(value: Option<&Value>, path: &str, found: &mut Vec<String>) {
    let path = format!("{path}.agent");
    match value {
        None => {}
        Some(Value::String(text)) if !text.is_empty() => {}
        Some(Value::String(_)) => {
            found.push(format!(
                "{path}: Too small: expected string to have >=1 characters"
            ));
        }
        other => found.push(wrong_type_of(&path, "string", other)),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::projects::repo::{ContextSettings, TrackerSettings};

    fn problem(value: Value) -> Option<String> {
        other_settings_problem(value.as_object().unwrap())
    }

    #[test]
    fn needs_at_least_one_context_source() {
        assert_eq!(
            problem(json!({"context": {"sources": []}})).as_deref(),
            Some("context.sources: Give at least one context source")
        );
    }

    #[test]
    fn fills_every_field_of_an_empty_file() {
        assert_eq!(problem(json!({})), None);
        // The pipeline default (DEFAULT_PIPELINE) is filled by the daemon: `stages` stays empty.
        let sources = ContextSettings::default().sources;
        let kinds: Vec<&str> = sources.iter().map(|source| source.kind.as_str()).collect();
        assert_eq!(kinds, ["manual", "github-issue"]);
        let tracker = TrackerSettings::default();
        assert_eq!(
            (
                tracker.kind.as_str(),
                tracker.create_issue.as_str(),
                tracker.link_in_pr
            ),
            ("github", "manual", true)
        );
    }

    #[test]
    fn opens_issues_only_when_asked_unless_the_file_says_otherwise() {
        for tracker in [json!({}), json!({"type": "github"})] {
            assert_eq!(problem(json!({"tracker": tracker})), None);
        }
        assert_eq!(TrackerSettings::default().create_issue, "manual");
        for value in ["never", "manual", "on-spec-approved", "on-pr"] {
            assert_eq!(problem(json!({"tracker": {"createIssue": value}})), None);
        }
        assert_eq!(
            problem(json!({"tracker": {"createIssue": "always"}})).as_deref(),
            Some(
                "tracker.createIssue: Invalid option: expected one of \"never\"|\"manual\"|\"on-spec-approved\"|\"on-pr\""
            )
        );
    }

    #[test]
    fn takes_auto_or_ask_as_the_permission_mode_of_the_agents() {
        assert_eq!(problem(json!({"agents": {}})), None);
        assert_eq!(problem(json!({"agents": {"permissionMode": "ask"}})), None);
        assert_eq!(
            problem(json!({"agents": {"permissionMode": "yolo"}})).as_deref(),
            Some("agents.permissionMode: Invalid option: expected one of \"auto\"|\"ask\"")
        );
    }

    #[test]
    fn takes_a_whole_number_of_zero_or_more_as_the_most_send_backs() {
        for good in [json!(0), json!(3)] {
            assert_eq!(problem(json!({"agents": {"maxSendBacks": good}})), None);
        }
        let wrong = |value: Value| problem(json!({"agents": {"maxSendBacks": value}}));
        assert_eq!(
            wrong(json!(-1)).as_deref(),
            Some("agents.maxSendBacks: Too small: expected number to be >=0")
        );
        assert_eq!(
            wrong(json!(1.5)).as_deref(),
            Some("agents.maxSendBacks: Invalid input: expected int, received number")
        );
        assert_eq!(
            wrong(json!("2")).as_deref(),
            Some("agents.maxSendBacks: Invalid input: expected number, received string")
        );
        assert_eq!(
            wrong(Value::Null).as_deref(),
            Some("agents.maxSendBacks: Invalid input: expected number, received null")
        );
    }

    #[test]
    fn takes_zero_or_five_to_1440_minutes_before_an_idle_agent_pauses() {
        for good in [json!(0), json!(5), json!(30), json!(1440)] {
            assert_eq!(
                problem(json!({"agents": {"pauseIdleAfterMinutes": good}})),
                None
            );
        }
        let wrong = |value: Value| problem(json!({"agents": {"pauseIdleAfterMinutes": value}}));
        for out in [json!(1), json!(4), json!(1441)] {
            assert_eq!(
                wrong(out).as_deref(),
                Some("agents.pauseIdleAfterMinutes: 0 (off) or 5 to 1440")
            );
        }
        assert_eq!(
            wrong(json!(-1)).as_deref(),
            Some("agents.pauseIdleAfterMinutes: Too small: expected number to be >=0")
        );
        assert_eq!(
            wrong(json!("30")).as_deref(),
            Some("agents.pauseIdleAfterMinutes: Invalid input: expected number, received string")
        );
    }

    #[test]
    fn takes_1_to_1440_minutes_before_a_question_to_the_parent_goes_to_the_owner() {
        let ask = |value: Value| problem(json!({"agents": {"askParentMinutes": value}}));
        for good in [json!(1), json!(15), json!(1440)] {
            assert_eq!(ask(good), None);
        }
        for out in [json!(0), json!(1441)] {
            assert_eq!(
                ask(out).as_deref(),
                Some("agents.askParentMinutes: 1 to 1440")
            );
        }
        assert_eq!(
            ask(json!(1.5)).as_deref(),
            Some("agents.askParentMinutes: Invalid input: expected int, received number")
        );
        assert_eq!(
            ask(json!("5")).as_deref(),
            Some("agents.askParentMinutes: Invalid input: expected number, received string")
        );
    }

    #[test]
    fn takes_0_to_1440_minutes_and_a_boolean_for_the_stall_notices() {
        for key in ["subtaskIdleMinutes", "subtaskQuietMinutes"] {
            let stall = |value: u64| problem(json!({"agents": {key: value}}));
            assert_eq!(stall(0), None);
            assert_eq!(stall(1440), None);
            let wanted = format!("agents.{key}: 0 (off) or 1 to 1440");
            assert_eq!(stall(1441), Some(wanted));
        }
        let review = |value: Value| problem(json!({"agents": {"subtaskReviewNotice": value}}));
        assert_eq!(review(json!(true)), None);
        assert!(review(json!(5)).is_some());
    }

    #[test]
    fn takes_only_a_boolean_to_wait_for_merged_subtasks() {
        let wait = |value: Value| problem(json!({"agents": {"waitForMergedSubtasks": value}}));
        assert_eq!(wait(json!(true)), None);
        assert_eq!(wait(json!(false)), None);
        assert_eq!(
            wait(json!("yes")).as_deref(),
            Some("agents.waitForMergedSubtasks: Invalid input: expected boolean, received string")
        );
    }

    #[test]
    fn reads_context_sources_by_type() {
        let sources = json!([
            {"type": "mcp", "name": "Jira", "prompt": "Read {ref} with the jira MCP server"},
            {"type": "skill", "name": "Ticket", "skill": "fetch-ticket"}
        ]);
        assert_eq!(problem(json!({"context": {"sources": sources}})), None);
        let missing = problem(json!({"context": {"sources": [{"type": "mcp", "name": "Jira"}]}}));
        assert_eq!(
            missing.as_deref(),
            Some("context.sources.0.prompt: Invalid input: expected string, received undefined")
        );
    }

    #[test]
    fn joins_the_problems_and_checks_the_type_of_a_source_and_a_flag() {
        let found = problem(json!({
            "context": {"sources": [{"type": "jira"}]},
            "tracker": {"type": "gitlab", "linkInPr": "yes"}
        }));
        assert_eq!(
            found.as_deref(),
            Some(
                "context.sources.0.type: Invalid input; tracker.type: Invalid option: expected one of \"github\"|\"none\"; tracker.linkInPr: Invalid input: expected boolean, received string"
            )
        );
    }

    #[test]
    fn takes_a_branch_name_with_project_id_and_slug_only() {
        let wrong = |value: Value| problem(json!({"git": {"branchName": value}}));
        assert_eq!(problem(json!({"git": {}})), None);
        assert_eq!(wrong(json!("{id}-{slug}")), None);
        assert_eq!(wrong(json!("{project}/{id}")), None);
        assert_eq!(
            wrong(json!("a/{title}")).as_deref(),
            Some("git.branchName: Unknown placeholder {title}")
        );
        assert_eq!(
            wrong(json!("a".repeat(256))).as_deref(),
            Some("git.branchName: Too long")
        );
        assert_eq!(
            wrong(json!("  ")).as_deref(),
            Some("git.branchName: Too small: expected string to have >=1 characters")
        );
        assert_eq!(
            wrong(json!(3)).as_deref(),
            Some("git.branchName: Invalid input: expected string, received number")
        );
        assert_eq!(
            problem(json!({"git": "x"})).as_deref(),
            Some("git: Invalid input: expected object, received string")
        );
    }
}
