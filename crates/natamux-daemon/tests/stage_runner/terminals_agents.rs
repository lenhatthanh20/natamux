//! `describe('the agent in each terminal')` of `stage-runner.test.ts`.

use natamux_daemon::stages::shells::LAUNCH_GRACE_MS;
use serde_json::json;

use crate::Fixture;
use crate::support::SIZE;

fn agent_in(f: &Fixture, id: &str, terminal: &str) -> Option<String> {
    f.runner.run.agent_in(id, terminal)
}

fn typed(
    f: &Fixture,
    id: &str,
    line: &str,
    program: Option<&str>,
    lines: &[&str],
) -> crate::FakePty {
    f.terminals.run(id, line, "2", SIZE).unwrap();
    let pty = f.ptys().pop().unwrap();
    pty.set_program(program);
    pty.state().command_lines = Some(lines.iter().map(|line| line.to_string()).collect());
    pty
}

fn with_task(f: &Fixture, input: serde_json::Value) -> String {
    let task = f.created(input);
    f.with_workspace(&task.id);
    task.id
}

#[test]
fn names_the_agent_a_person_typed_into_an_extra_shell_not_the_agent_of_the_task() {
    let f = Fixture::new();
    let id = with_task(
        &f,
        json!({ "title": "Export tasks", "agent": "claude-code" }),
    );
    let lines = [
        "node /usr/local/bin/codex",
        "/usr/local/lib/codex/vendor/codex",
    ];
    typed(&f, &id, "codex", Some("node"), &lines);

    assert_eq!(agent_in(&f, &id, "2").as_deref(), Some("codex"));
}

#[test]
fn names_an_agent_typed_by_hand_when_the_task_has_another_agent() {
    let f = Fixture::new();
    let id = with_task(&f, json!({ "title": "Export tasks", "agent": "gemini" }));
    typed(&f, &id, "claude", Some("claude"), &["claude"]);

    assert_eq!(agent_in(&f, &id, "2").as_deref(), Some("claude-code"));
    assert_eq!(f.task(&id).agent.as_deref(), Some("gemini"));
}

#[test]
fn names_an_agent_that_a_wrapper_such_as_npx_starts() {
    let f = Fixture::new();
    let id = with_task(&f, json!({ "title": "Export tasks" }));
    let lines = [
        "node /usr/local/bin/npx @openai/codex",
        "node /home/u/.npm/_npx/1a2b/node_modules/.bin/codex",
    ];
    typed(&f, &id, "npx @openai/codex", Some("node"), &lines);

    assert_eq!(agent_in(&f, &id, "2").as_deref(), Some("codex"));
}

#[test]
fn follows_the_agents_a_person_starts_and_quits_in_an_extra_shell() {
    let f = Fixture::new();
    let id = with_task(
        &f,
        json!({ "title": "Export tasks", "agent": "claude-code" }),
    );
    f.terminals.run(&id, "claude", "2", SIZE).unwrap();
    let pty = f.ptys().pop().unwrap();
    let set = |lines: &[&str]| {
        pty.state().command_lines = Some(lines.iter().map(|line| line.to_string()).collect());
    };

    set(&["claude"]);
    assert_eq!(agent_in(&f, &id, "2").as_deref(), Some("claude-code"));
    set(&[]);
    assert_eq!(agent_in(&f, &id, "2"), None);
    set(&["node /usr/local/bin/codex"]);
    assert_eq!(agent_in(&f, &id, "2").as_deref(), Some("codex"));
    // The shell itself ended.
    f.terminals.close_one(&id, "2");
    assert_eq!(agent_in(&f, &id, "2"), None);
}

#[test]
fn names_no_agent_when_the_processes_cannot_be_read() {
    let f = Fixture::new();
    let id = with_task(
        &f,
        json!({ "title": "Export tasks", "agent": "claude-code" }),
    );
    f.terminals.run(&id, "codex", "2", SIZE).unwrap();
    // The fake pty has no list of processes (None), as when `ps` fails.
    assert!(f.ptys().pop().unwrap().state().command_lines.is_none());

    assert_eq!(agent_in(&f, &id, "2"), None);
}

#[test]
fn names_no_agent_for_a_program_that_is_not_one() {
    let f = Fixture::new();
    let id = with_task(
        &f,
        json!({ "title": "Export tasks", "agent": "claude-code" }),
    );
    typed(&f, &id, "vim notes.md", Some("vim"), &["vim notes.md"]);

    assert_eq!(agent_in(&f, &id, "2"), None);
    assert_eq!(agent_in(&f, &id, "3"), None);
}

// Regression (T-0515 M320): any program in a shell opened by hand counted as an agent, so a phone
// reply was typed into it.
#[test]
fn only_a_known_agent_runs_as_an_agent_in_a_shell_opened_by_hand() {
    let f = Fixture::new();
    let id = with_task(
        &f,
        json!({ "title": "Export tasks", "agent": "claude-code" }),
    );
    let pty = typed(&f, &id, "sleep 100", Some("sleep"), &["sleep 100"]);
    assert!(!f.runner.run.agent_runs(&id, "2"));

    pty.set_program(Some("node"));
    pty.state().command_lines = Some(vec!["node /usr/local/bin/codex".into()]);
    assert!(f.runner.run.agent_runs(&id, "2"));
}

#[test]
fn a_program_that_the_project_lists_runs_as_its_agent() {
    let f = Fixture::new();
    let id = with_task(&f, json!({ "title": "Export tasks" }));
    let lines = ["/opt/tools/my-claude --verbose"];
    typed(&f, &id, "my-claude", Some("my-claude"), &lines);
    assert!(!f.runner.run.agent_runs(&id, "2"));

    let own = ("my-claude".to_string(), "claude-code".to_string());
    f.settings.lock().unwrap().agents.programs = [own].into();
    assert!(f.runner.run.agent_runs(&id, "2"));
    assert_eq!(agent_in(&f, &id, "2").as_deref(), Some("claude-code"));
}

// Regression (T-0515 review 2): a shell with a dev server made a second, fresh `ps` at every poll
// of the terminal list.
#[test]
fn a_busy_shell_with_no_agent_costs_one_shared_read_and_no_fresh_one() {
    let f = Fixture::new();
    let id = with_task(
        &f,
        json!({ "title": "Export tasks", "agent": "claude-code" }),
    );
    let pty = typed(&f, &id, "sleep 100", Some("sleep"), &["sleep 100"]);
    let before = pty.state().command_reads;

    assert!(!f.runner.run.agent_runs(&id, "2"));
    assert_eq!(pty.state().command_reads - before, 1);

    // The one-off look of a paste reads once more, from a `ps` that starts now.
    assert!(!f.runner.run.agent_runs_now(&id, "2"));
    assert_eq!(pty.state().command_reads - before, 3);
}

#[test]
fn names_the_agent_it_started_where_the_processes_cannot_be_listed() {
    let f = Fixture::new();
    let task = f.created(json!({ "title": "Export tasks" }));
    // The new workspace starts the stage with the agent picked here, not the default one.
    let make = || {
        f.with_workspace(&task.id);
        Ok(())
    };
    f.runner
        .run
        .start_by_hand(&task.id, "gemini", None, Some(&make))
        .unwrap();
    f.settle();
    let pty = f.pty(0);
    pty.set_program(Some("node"));
    let set = |lines: Option<&[&str]>| {
        pty.state().command_lines =
            lines.map(|lines| lines.iter().map(|line| line.to_string()).collect());
    };

    set(None);
    assert_eq!(agent_in(&f, &task.id, "1").as_deref(), Some("gemini"));
    // Just after the launch the agent may not be up yet.
    set(Some(&[]));
    assert_eq!(agent_in(&f, &task.id, "1").as_deref(), Some("gemini"));
    // Later, the processes tell: the agent ended and another program runs.
    f.advance(LAUNCH_GRACE_MS + 1);
    set(Some(&["vim notes.md"]));
    assert_eq!(agent_in(&f, &task.id, "1"), None);
    set(Some(&["codex"]));
    assert_eq!(agent_in(&f, &task.id, "1").as_deref(), Some("codex"));
}

/// T-0420: the shell of a stage tells the dashboards when it starts, before the runner notes its
/// agent. A list read in between has the shell with no agent, so its pane shows no stage. The
/// dashboards are told once more after the note.
#[test]
fn a_stage_start_tells_the_shells_again_once_its_agent_is_noted() {
    use natamux_daemon::shared::event_bus::DaemonMessage;

    let f = Fixture::new();
    let task = f.implementing("implement");
    let messages = f.messages.lock().unwrap().clone();
    let launched = messages.iter().position(|message| match message {
        DaemonMessage::TaskUpdated { event, .. } => event.kind == "agent.launched",
        _ => false,
    });
    let told = messages.iter().rposition(|message| {
        matches!(message, DaemonMessage::ShellsChanged { task_id } if *task_id == task.id)
    });
    assert!(launched.is_some(), "no agent started");
    assert!(
        told > launched,
        "no shells.changed after the launch: the first list has no agent"
    );
    let started = f.last_of(&task.id, "stage.started").unwrap();
    let terminal = started.payload["terminal"].as_str().unwrap().to_string();
    assert!(f.runner.run.agent_runs(&task.id, &terminal));
}
