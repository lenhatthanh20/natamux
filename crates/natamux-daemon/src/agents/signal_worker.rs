//! The signals thread: what each job of `GenericSignals` does to its task.

use std::sync::{Arc, OnceLock};

use natamux_agents::custom::custom_agent;
use natamux_core::js::parse_iso_millis;
use natamux_core::privacy::redact::redact_text;
use serde_json::{Map, Value, json};

use super::{Job, START_BELL_MS, has_hooks};
use crate::agents::agent_exit::{is_error, stage_left};
use crate::agents::failure_cause::{ResetOf, plan_limit};
use crate::agents::lane_report::{RESUME_FAILED, report_lane};
use crate::agents::launch_text::quoted;
use crate::agents::runner::AgentLaunch;
use crate::tasks::records::ActivityOptions;
use crate::tasks::service::TaskService;

/// The part of the daemon's variables for an agent: `NATAMUX_<name>_COMMAND`.
fn variable_name(agent: &str) -> String {
    if agent == "claude-code" {
        "CLAUDE".to_string()
    } else {
        agent.to_uppercase()
    }
}

/// Where the user changes an agent's command: the variable the daemon reads, or Settings > Agents
/// for a custom agent.
fn command_hint(agent: &str) -> String {
    if custom_agent(agent).is_some() {
        return "change its command in Settings > Agents".into();
    }
    let name = variable_name(agent);
    format!("set NATAMUX_{name}_COMMAND to its command")
}

/// Where the user changes the words an agent starts with.
fn words_hint(agent: &str) -> String {
    if custom_agent(agent).is_some() {
        return "its command in Settings > Agents".into();
    }
    let name = variable_name(agent);
    format!("the words in NATAMUX_{name}_ARGS")
}

/// The words hint, after the task's model when one was passed: a wrong name can end the agent.
fn launch_hint(launch: &AgentLaunch) -> String {
    let words = words_hint(&launch.agent);
    match &launch.model {
        Some(model) => format!("the model {model} (Edit the task), {words}"),
        None => words,
    }
}

fn terminal_label(terminal: &str) -> String {
    format!("Terminal {terminal}")
}

/// The signals thread: the only one that writes the task store for output.
pub(super) struct Worker {
    pub(super) tasks: TaskService,
    pub(super) resets: Arc<OnceLock<ResetOf>>,
}

impl Worker {
    pub(super) fn run(&self, job: Job) {
        match job {
            Job::Look {
                task_id,
                terminal,
                bell,
                now,
            } => self.look(&task_id, &terminal, bell, now),
            Job::Failed {
                task_id,
                launch,
                at,
                line,
            } => {
                // The words may come from a prompt that quotes them, not from the shell.
                if self.reported_since(&task_id, at) {
                    return;
                }
                let line = quoted(&redact_text(&line));
                let reason = format!(
                    "The agent did not start: \"{line}\". Install {}, or {}, then start the agent \
                     again.",
                    launch.program,
                    command_hint(&launch.agent)
                );
                self.apply(
                    &task_id,
                    json!({
                        "source": "system",
                        "type": "agent.failed",
                        // `quote`: the terminal's part of the reason. The notice to a parent
                        // puts it in the data frame.
                        "payload": {
                            "reason": reason,
                            "quote": line,
                            "terminal": launch.terminal,
                        },
                    }),
                );
            }
            Job::SignIn {
                task_id,
                launch,
                line,
            } => {
                // One space between words, as in the question that the notice reads.
                let words: Vec<&str> = line.split_whitespace().collect();
                let line = quoted(&redact_text(&words.join(" ")));
                let message = format!(
                    "{} asks you to sign in: \"{line}\". Sign in in {}. If the agent then lost \
                     the prompt, send it again.",
                    launch.program,
                    terminal_label(&launch.terminal)
                );
                self.apply(
                    &task_id,
                    json!({
                        "source": "system",
                        "type": "agent.asked",
                        "payload": {
                            "reason": "sign in",
                            "message": message,
                            "quote": line,
                            "terminal": launch.terminal,
                        },
                    }),
                );
            }
            Job::Ended {
                task_id,
                launch,
                at,
                line,
                code,
                output,
            } => match code {
                Some(code) if self.reported_since(&task_id, at) => {
                    self.exited(&task_id, &launch, code, output);
                }
                _ if self.reported_since(&task_id, at) => {}
                // It went on with an old session, after a restart or a Resume: one it cannot find
                // is no failure.
                _ if launch.restored || !launch.prompted => {
                    self.not_resumed(&task_id, &launch, code, output);
                }
                _ => self.ended(&task_id, &launch, line.as_deref(), output),
            },
            Job::Exited {
                task_id,
                launch,
                code,
                output,
            } => self.exited(&task_id, &launch, code, output),
            Job::Barrier(done) => {
                let _ = done.send(());
            }
        }
    }

    /// An agent event exists at or after the launch: the agent works, so a failure line is
    /// not about its start. An unreadable event list counts as reported.
    fn reported_since(&self, task_id: &str, at: i64) -> bool {
        let Ok(events) = self.tasks.list_events(task_id) else {
            return true;
        };
        events.iter().any(|entry| {
            entry.event.source == "agent"
                && parse_iso_millis(&entry.event.at).is_some_and(|when| when >= at)
        })
    }

    /// Fails the stage that an agent leaves when it ends with an error after it was up.
    fn exited(&self, task_id: &str, launch: &AgentLaunch, code: i64, output: Option<String>) {
        if !is_error(code) {
            return;
        }
        let Some(stage) = stage_left(&self.tasks, task_id, &launch.terminal) else {
            return;
        };
        let reason = format!("agent exited with code {code}");
        self.failed(task_id, launch, (&reason, None), Some(&stage), output);
    }

    /// Asks the owner about a stage whose agent went on with its session and ended at once.
    fn not_resumed(
        &self,
        task_id: &str,
        launch: &AgentLaunch,
        code: Option<i64>,
        output: Option<String>,
    ) {
        if code.is_some_and(|code| !is_error(code)) {
            return;
        }
        let Some(stage) = stage_left(&self.tasks, task_id, &launch.terminal) else {
            return;
        };
        let message = format!(
            "{} could not resume its session in {}. Resume the stage to start it again",
            launch.program,
            terminal_label(&launch.terminal)
        );
        let facts = json!({
            "reason": "could not resume its session",
            "lastOutput": output,
        });
        let lane = (stage.as_str(), launch.terminal.as_str());
        report_lane(&self.tasks, task_id, lane, RESUME_FAILED, facts, &message);
    }

    /// `agent.failed` with the last lines of the terminal. A plan limit in them goes first in the
    /// reason, with its reset time: starting the agent again before then changes nothing. The
    /// lines themselves stay out of the reason. `quote`: the line of the terminal that it quotes.
    fn failed(
        &self,
        task_id: &str,
        launch: &AgentLaunch,
        (reason, quote): (&str, Option<&str>),
        stage: Option<&str>,
        output: Option<String>,
    ) {
        let mut payload = Map::new();
        payload.insert("reason".into(), json!(reason));
        if let Some(quote) = quote {
            payload.insert("quote".into(), json!(quote));
        }
        payload.insert("terminal".into(), json!(launch.terminal));
        if let Some(stage) = stage {
            payload.insert("stage".into(), json!(stage));
        }
        if let Some(output) = output {
            if let Some(limit) = plan_limit(&output, &launch.agent, self.resets.get()) {
                let reason = format!("{}: {reason}", limit.cause);
                payload.insert("reason".into(), json!(reason));
                if let Some(at) = limit.resets_at {
                    payload.insert("resetsAt".into(), json!(at));
                }
            }
            payload.insert("lastOutput".into(), json!(output));
        }
        self.apply(
            task_id,
            json!({ "source": "system", "type": "agent.failed", "payload": payload }),
        );
    }

    /// Fails the task of an agent that ended with an error right after its start.
    fn ended(
        &self,
        task_id: &str,
        launch: &AgentLaunch,
        line: Option<&str>,
        output: Option<String>,
    ) {
        let line = line.map(redact_text);
        let quote = line.as_deref();
        let said = quote.map_or(String::new(), |line| format!(": \"{line}\""));
        let reason = format!(
            "The agent ended right after it started{said}. Read {} for the cause (sign-in, \
             version, {}), fix it, then start the agent again.",
            terminal_label(&launch.terminal),
            launch_hint(launch)
        );
        self.failed(task_id, launch, (&reason, quote), None, output);
    }

    fn apply(&self, task_id: &str, input: Value) {
        if let Err(error) = self.tasks.apply_event(task_id, Some(&input)) {
            eprintln!("Could not apply a signal of {task_id}: {error}");
        }
    }

    fn look(&self, task_id: &str, terminal: &str, bell: bool, now: i64) {
        let Ok(task) = self.tasks.get_task(task_id) else {
            return;
        };
        if task.state != natamux_proto::tasks::task::TaskState::Running {
            return;
        }
        let hooks_tell = task.agent.as_deref().is_some_and(has_hooks);
        if !hooks_tell && bell {
            let launched = self.tasks.list_events(task_id).ok().and_then(|events| {
                events
                    .into_iter()
                    .rfind(|entry| entry.event.kind == "agent.launched")
            });
            let just_started = launched.is_some_and(|entry| {
                parse_iso_millis(&entry.event.at).is_some_and(|at| now - at < START_BELL_MS)
            });
            if just_started {
                return;
            }
            self.apply(
                task_id,
                json!({
                    "source": "agent",
                    "type": "agent.asked",
                    // Inside a group, the terminal tells which stage asks.
                    "payload": { "reason": "terminal bell", "terminal": terminal },
                }),
            );
            return;
        }
        // Output also comes from a redraw or the user's typing, so only a hook ends a background
        // wait.
        let options = ActivityOptions {
            ends_wait: false,
            ..ActivityOptions::default()
        };
        if let Err(error) = self.tasks.record_activity(task_id, options) {
            eprintln!("Could not record the activity of {task_id}: {error}");
        }
    }
}
