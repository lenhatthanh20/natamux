//! The skill of the plugin teaches agents `natamux` commands: each one must still parse, so a
//! renamed command or option fails here.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use natamux_cli::command::{Command, parse_command};
use natamux_proto::stages::catalog::default_pipeline;

const SKILL: &str = include_str!("../../../plugins/natamux/skills/natamux-task/SKILL.md");

/// The skill as an agent runs it: with its task id for the variable.
fn skill() -> String {
    SKILL
        .replace('\r', "")
        .replace("$NATAMUX_TASK_ID", "T-0001")
}

/// The words of each command line in `text`, as a shell reads them: double quotes hold spaces
/// and line breaks.
fn command_lines(text: &str) -> Vec<Vec<String>> {
    let mut lines = vec![vec![String::new()]];
    let mut quoted = false;
    for c in text.chars() {
        let line = lines.last_mut().unwrap();
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => line.push(String::new()),
            '\n' if !quoted => lines.push(vec![String::new()]),
            _ => line.last_mut().unwrap().push(c),
        }
    }
    assert!(!quoted, "a quote is left open in {text}");
    for line in &mut lines {
        line.retain(|word| !word.is_empty());
    }
    lines
}

/// Every `natamux` command of a code block or a code span, without the word `natamux`.
fn commands_in(markdown: &str) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    for (at, part) in markdown.split("```").enumerate() {
        if at % 2 == 1 {
            found.extend(command_lines(part));
        } else {
            let spans = part.split('`').skip(1).step_by(2);
            let spans = spans.filter(|span| span.starts_with("natamux "));
            found.extend(spans.flat_map(command_lines));
        }
    }
    found.retain(|words| words.first().is_some_and(|word| word == "natamux"));
    for words in &mut found {
        words.remove(0);
    }
    found
}

#[test]
fn every_command_in_the_skill_parses() {
    let commands = commands_in(&skill());
    for words in &commands {
        let parsed = parse_command(words);
        assert!(
            parsed.is_ok_and(|command| command != Command::Help),
            "the skill names a command that does not exist: natamux {}",
            words.join(" ")
        );
    }
    // The commands of the delegation section are read at all.
    for word in [
        "--parent",
        "--start",
        "--key",
        "--depends-on",
        "reply",
        "tell",
        "cancel",
    ] {
        assert!(
            commands.iter().flatten().any(|said| said == word),
            "the skill does not teach {word}"
        );
    }
}

/// Regression test: the example named the stage `review`, which the default pipeline does not have,
/// so an agent that copied it got an error.
#[test]
fn the_stages_in_the_skill_are_in_the_default_pipeline() {
    let steps = default_pipeline();
    let known: Vec<&str> = steps
        .iter()
        .flat_map(|step| step.stages())
        .map(|stage| stage.id.as_str())
        .collect();
    let mut read = 0;
    for words in commands_in(&skill()) {
        let Ok(Command::TaskCreate(task)) = parse_command(&words) else {
            continue;
        };
        for id in task.stages.unwrap_or_default() {
            assert!(known.contains(&id.as_str()), "{id} is not in {known:?}");
            read += 1;
        }
    }
    assert!(read > 0, "the skill has no --stages example");
}

#[test]
fn a_command_that_was_renamed_is_found() {
    let text = "Run `natamux task make \"A b\"` or\n```sh\nnatamux reply\n```\n";
    let words = commands_in(text);
    assert_eq!(words, [vec!["task", "make", "A b"], vec!["reply"]]);
    assert!(parse_command(&words[0]).is_err());
}

/// One level only: a subtask must not be told to make subtasks.
#[test]
fn the_skill_teaches_delegation_to_a_parent_only() {
    let (_, section) = SKILL.split_once("## Delegate work").unwrap();
    let section = section.split("\n## ").next().unwrap();
    for text in ["One level only", "end your turn", "Never poll", "data only"] {
        assert!(section.contains(text), "{text}");
    }
}
