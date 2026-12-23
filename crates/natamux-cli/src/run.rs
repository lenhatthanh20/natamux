//! The command's entry (`packages/cli/src/run.ts`): exit codes, the token and the task of the
//! terminal.

use std::collections::HashMap;

use natamux_agents::claude_version::knows_interrupt;
use natamux_agents::hook_files::{WorkspaceHooks, workspace_file};

use crate::access;
use crate::command::{Command, parse_command};
use crate::daemon::{DaemonClient, Transport};
use crate::execute::{execute, print_json};
use crate::format::{DEFAULT_URL, usage};
use crate::hook::run_hook_command;
use crate::hooks::claude_code_hook_settings;
use crate::statusline::run_statusline;
use crate::task_execute::{NoAgent, take_parent_agent};

pub const EXIT_OK: u8 = 0;
pub const EXIT_FAILED: u8 = 1;
pub const EXIT_USAGE: u8 = 2;

/// Where the command prints. Tests keep the text.
pub trait Io {
    fn stdout(&mut self, text: &str);
    fn stderr(&mut self, text: &str);
}

#[derive(Clone, Debug, Default)]
pub struct Env(HashMap<String, String>);

impl Env {
    pub fn from_process() -> Env {
        Env(std::env::vars_os()
            .map(|(name, value)| {
                (
                    name.to_string_lossy().into_owned(),
                    value.to_string_lossy().into_owned(),
                )
            })
            .collect())
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    /// The value without spaces around it, None when that is empty.
    pub fn trimmed(&self, name: &str) -> Option<&str> {
        self.get(name)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }
}

impl<const N: usize> From<[(&str, &str); N]> for Env {
    fn from(pairs: [(&str, &str); N]) -> Env {
        Env(pairs
            .into_iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect())
    }
}

/// The address of the daemon, with no "/" at the end.
pub fn daemon_url(env: &Env) -> String {
    env.trimmed("NATAMUX_URL")
        .unwrap_or(DEFAULT_URL)
        .trim_end_matches('/')
        .to_string()
}

/// `ask`, `done` and `task show` run inside a task's terminal, which knows its task: without an
/// id they take NATAMUX_TASK_ID. Err is what to say when it is not set.
fn task_of_terminal(command: &mut Command, env: &Env) -> Result<(), &'static str> {
    let (id, missing) = match command {
        Command::AgentAsk { id, .. } | Command::AgentDone { id, .. } => (
            id,
            "Name the task with --task T-42, or set NATAMUX_TASK_ID.\n",
        ),
        Command::TaskShow { id, .. } => (
            id,
            "Name the task, for example natamux task show T-42, or set NATAMUX_TASK_ID.\n",
        ),
        _ => return Ok(()),
    };
    if id.is_none() {
        *id = Some(env.trimmed("NATAMUX_TASK_ID").ok_or(missing)?.to_string());
    }
    Ok(())
}

/// Returns the exit code: 0 done, 1 the request failed, 2 the command line is wrong.
/// `connect(base_url, token)` makes the transport to the daemon.
pub async fn run_cli<T: Transport>(
    argv: &[String],
    env: &Env,
    io: &mut dyn Io,
    read_stdin: &dyn Fn() -> Vec<u8>,
    connect: &dyn Fn(&str, &str) -> T,
) -> u8 {
    if argv == ["statusline"] {
        return run_statusline(env, io, read_stdin, connect).await;
    }
    if argv.first().map(String::as_str) == Some("hook") {
        return run_hook_command(
            argv.get(1..).unwrap_or_default(),
            env,
            io,
            read_stdin,
            connect,
        )
        .await;
    }

    let mut command = match parse_command(argv) {
        Ok(command) => command,
        Err(error) => {
            io.stderr(&format!("{}\nRun \"natamux help\" for usage.\n", error.0));
            return EXIT_USAGE;
        }
    };

    match &command {
        Command::Help => {
            io.stdout(&usage());
            return EXIT_OK;
        }
        Command::Skill(topic) => {
            io.stdout(&topic.text());
            return EXIT_OK;
        }
        // It only prints settings, so it needs no token and does not call the daemon.
        Command::HooksClaudeCode => {
            let interrupt = knows_interrupt("claude");
            print_json(io, &claude_code_hook_settings(&daemon_url(env), interrupt));
            return EXIT_OK;
        }
        Command::HooksFile(agent) => {
            if let Some(file) = workspace_file(agent, WorkspaceHooks::default()) {
                io.stdout(&file.content);
            }
            return EXIT_OK;
        }
        // Works on the files, with the daemon stopped: no token.
        Command::PurgeData(purge) => return crate::purge_data_command::run(purge, env, io),
        _ => {}
    }

    if let Err(message) = task_of_terminal(&mut command, env) {
        io.stderr(message);
        return EXIT_USAGE;
    }

    let config = match access::find(env, connect).await {
        Ok(config) => config,
        Err((message, code)) => {
            io.stderr(&message);
            return code;
        }
    };
    let transport = connect(&config.base_url, &config.token);
    let client = DaemonClient::new(&config.base_url, transport);
    match take_parent_agent(&mut command, &client).await {
        Ok(()) => {}
        Err(NoAgent::Failed(message)) => {
            io.stderr(&format!("Error: {message}\n"));
            return EXIT_FAILED;
        }
        Err(NoAgent::Usage(message)) => {
            io.stderr(&format!("{message}\n"));
            return EXIT_USAGE;
        }
    }
    match execute(&command, &client, io, env).await {
        Ok(()) => EXIT_OK,
        Err(message) => {
            io.stderr(&format!("Error: {message}\n"));
            EXIT_FAILED
        }
    }
}
