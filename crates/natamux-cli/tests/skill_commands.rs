//! `natamux skill` and its pages, which are also the skill of the plugin. They teach agents
//! `natamux` commands: each one must still parse, so a renamed command or option fails here.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use natamux_cli::command::{Command, parse_command};
use natamux_cli::run::{EXIT_OK, EXIT_USAGE, Env};
use natamux_cli::skill_command::TOPICS;
use natamux_proto::stages::catalog::default_pipeline;
use support::*;

/// A page as an agent gets it, without a token and without the daemon.
fn page(argv: &[&str]) -> String {
    let result = run_plain(argv, Env::default());
    assert_eq!(result.code, EXIT_OK, "{argv:?}: {}", result.stderr);
    assert!(result.calls.is_empty());
    assert!(result.stdout.starts_with("# "), "{argv:?} has front matter");
    result.stdout
}

/// Every page as an agent runs it: with its task id for the variable.
fn pages() -> Vec<(&'static str, String)> {
    let mut pages = vec![("task", page(&["skill"]))];
    pages.extend(TOPICS.iter().map(|t| (t.name, page(&["skill", t.name]))));
    for (_, text) in &mut pages {
        *text = text.replace("$NATAMUX_TASK_ID", "T-0001");
    }
    pages
}

/// The pages an agent acts on; the others also hold commands for the user.
fn agent_pages() -> String {
    let own = |name: &str| ["task", "subtasks"].contains(&name);
    let pages = pages().into_iter().filter(|(name, _)| own(name));
    pages.map(|(_, text)| text).collect()
}

#[test]
fn the_first_page_names_every_topic() {
    let first = page(&["skill"]);
    for topic in &TOPICS {
        let command = format!("`natamux skill {}`", topic.name);
        assert!(first.contains(&command), "{command}");
    }
}

#[test]
fn an_unknown_topic_names_the_known_ones() {
    let result = run_plain(&["skill", "nope"], Env::default());
    assert_eq!(result.code, EXIT_USAGE);
    assert!(result.stderr.contains("subtasks, stages, config"));
}

/// Regression test: the skill told agents to make a follow-up task, which the daemon refuses: the
/// token of a task makes subtasks of that task only.
#[test]
fn an_agent_is_told_to_make_subtasks_only() {
    for words in commands_in(&agent_pages()) {
        if let Ok(Command::TaskCreate(task)) = parse_command(&words) {
            assert_eq!(task.parent_id.as_deref(), Some("T-0001"), "{words:?}");
        }
    }
}

/// The words of each command line in `text`, as a shell reads them: quotes hold spaces, line
/// breaks and the other kind of quote.
fn command_lines(text: &str) -> Vec<Vec<String>> {
    let mut lines = vec![vec![String::new()]];
    let mut quote = None;
    for c in text.chars() {
        let line = lines.last_mut().unwrap();
        match c {
            _ if quote == Some(c) => quote = None,
            '"' | '\'' if quote.is_none() => quote = Some(c),
            ' ' if quote.is_none() => line.push(String::new()),
            '\n' if quote.is_none() => lines.push(vec![String::new()]),
            _ => line.last_mut().unwrap().push(c),
        }
    }
    assert!(quote.is_none(), "a quote is left open in {text}");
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
    for (name, text) in pages() {
        for words in commands_in(&text) {
            let parsed = parse_command(&words);
            assert!(
                words == ["help"] || parsed.is_ok_and(|command| command != Command::Help),
                "{name} names a command that does not exist: natamux {}",
                words.join(" ")
            );
        }
    }
    // The commands of the delegation page are read at all.
    let commands = commands_in(&agent_pages());
    for word in [
        "--parent",
        "--start",
        "--key",
        "--depends-on",
        "reply",
        "--to-owner",
        "tell",
        "cancel",
        "back",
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
    for words in commands_in(&agent_pages()) {
        let Ok(Command::TaskCreate(task)) = parse_command(&words) else {
            continue;
        };
        // Without the context stage, a subtask never reads its brief.
        if let Some(stages) = &task.stages {
            assert!(stages.iter().any(|id| id == "context"), "{stages:?}");
        }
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

#[test]
fn single_quotes_hold_spaces_and_double_quotes() {
    let words = command_lines("natamux reply T-1/q1 'Run `make`,\n\"then\" stop'");
    let answer = "Run `make`,\n\"then\" stop";
    assert_eq!(words, [["natamux", "reply", "T-1/q1", answer]]);
}

/// Regression test: agents copied the double quotes of the examples, and the shell ran the words in
/// backticks of their text.
#[test]
fn the_skill_gives_text_in_single_quotes() {
    for (name, text) in pages() {
        for before in ["ask", "--to parent", "--summary", "--reason", "--prompt"] {
            let double = format!("{before} \"");
            assert!(!text.contains(&double), "{name} has {double}");
        }
    }
}

/// One level only: a subtask must not be told to make subtasks.
#[test]
fn the_skill_teaches_delegation_to_a_parent_only() {
    for text in [page(&["skill"]), page(&["skill", "subtasks"])] {
        let rules = ["One level only", "end your turn", "Never poll", "data only"];
        let later = ["only a person can decide", "make a new subtask"];
        for said in rules.into_iter().chain(later) {
            assert!(text.contains(said), "{said}");
        }
    }
}
