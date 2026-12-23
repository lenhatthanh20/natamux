//! The agent routes of `routes/agents.ts`: the hooks, the activity and the usage of agents, start
//! an agent by hand, reopen the agent of a finished task, and a review comment for the agent.

use std::sync::Arc;

use hyper::body::Incoming;
use hyper::{HeaderMap, Request, StatusCode};
use natamux_agents::hooks::COPILOT_EVENT_FIELD;
use natamux_agents::launch::is_launchable;
use natamux_agents::usage::limits::claude_limits;
use natamux_core::agents::custom_agents::parse_custom_agents;
use natamux_core::js::js_trim;
use natamux_core::tasks::inputs::task_id_param;
use natamux_core::zod::{Issues, Rule, ZodError, object, string};
use natamux_proto::agents::claude_code::{TASK_ID_HEADER, TERMINAL_HEADER};
use natamux_proto::agents::custom::CustomAgentList;
use natamux_proto::tasks::task::Task;
use serde_json::{Value, json};

use crate::agents::custom_agents::save_custom_agents;
use crate::agents::errors::AgentError;
use crate::agents::parent_verbs::note_start;
use crate::http::agent_rules::Caller;
use crate::http::body::{DEFAULT_BODY_LIMIT, read_body};
use crate::http::errors::{
    Answer, hook_error, internal_error, json_answer, stage_error, zod_answer,
};
use crate::http::routes::stages::stage_answer;
use crate::http::routes::workspaces::branch_field;
use crate::http::server::{AppState, query_value};
use crate::stages::errors::{StageError, StageResult, action};
use crate::stages::picked_agent::Pick;
use crate::terminals::limits::MAIN_TERMINAL;
use crate::workspaces::errors::WorkspaceError;

/// A failed workspace as a stage error: a task error keeps its status, the rest is a 409.
fn workspace_failure(error: WorkspaceError) -> StageError {
    match error {
        WorkspaceError::Task(error) => StageError::Task(error),
        other => action(other.to_string()),
    }
}

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

struct StartBody {
    /// The agent to start, for `stage` only when it is given. None: each stage goes on with the
    /// one it has.
    agent: Option<String>,
    stage: Option<String>,
    prompt: Option<String>,
    base: Option<String>,
    branch: Option<String>,
}

/// `startAgentBodySchema`: every field is optional.
fn start_body(value: Option<&Value>) -> Result<StartBody, ZodError> {
    let mut issues = Issues::default();
    let mut parsed = None;
    if let Some(map) = object(value, &[], &mut issues) {
        let mut name = |field: &str| {
            string(
                Some(map.get(field)?),
                &[json!(field)],
                &[Rule::Min(1), Rule::Max(64)],
                &mut issues,
            )
        };
        let (agent, stage) = (name("agent"), name("stage"));
        let prompt = map.get("prompt").map(|prompt| {
            string(
                Some(prompt),
                &[json!("prompt")],
                &[Rule::Max(20_000)],
                &mut issues,
            )
        });
        // The base and the branch of a new workspace, for a task that has none.
        let base = map.get("base").and_then(|base| {
            string(
                Some(base),
                &[json!("base")],
                &[Rule::Min(1), Rule::Max(255)],
                &mut issues,
            )
        });
        let branch = branch_field(map, &mut issues);
        parsed = Some(StartBody {
            agent,
            stage,
            prompt: prompt.flatten(),
            base,
            branch,
        });
    }
    issues.into_result(parsed)
}

/// The user's custom agents (Settings > Agents).
pub fn custom_agents() -> Answer {
    let list = CustomAgentList {
        agents: natamux_agents::custom::custom_agents(),
    };
    json_answer(StatusCode::OK, &to_value(&list))
}

/// Replaces the whole list of custom agents. An agent token never gets here (`agent_may`).
pub async fn put_custom_agents(state: Arc<AppState>, body: Option<Value>) -> Answer {
    let agents = match parse_custom_agents(body.as_ref()) {
        Ok(agents) => agents,
        Err(error) => return zod_answer(&error),
    };
    let data_dir = state.data_dir.clone();
    let saved = tokio::task::spawn_blocking(move || {
        save_custom_agents(&data_dir, agents)?;
        Ok::<_, std::io::Error>(CustomAgentList {
            agents: natamux_agents::custom::custom_agents(),
        })
    })
    .await;
    match saved {
        Ok(Ok(list)) => json_answer(StatusCode::OK, &to_value(&list)),
        _ => internal_error(),
    }
}

/// What the agent of each task does now, from its last hook.
pub fn activity(state: &AppState) -> Answer {
    json_answer(
        StatusCode::OK,
        &json!({ "activity": Value::Object(state.hooks.activity()) }),
    )
}

/// The tokens and estimated cost of each task that has usage.
pub fn usage(state: &AppState) -> Answer {
    json_answer(
        StatusCode::OK,
        &json!({ "usage": Value::Object(state.usage.all()) }),
    )
}

/// The plan limits each agent told last, without windows that have reset.
pub fn limits(state: &AppState) -> Answer {
    json_answer(
        StatusCode::OK,
        &json!({ "limits": to_value(&state.usage.limits()) }),
    )
}

/// The `rate_limits` of Claude Code's status line input, sent by `natamux statusline`. Only
/// Claude Code tells its limits this way; Codex's come from its session file.
pub fn post_limits(state: &AppState, agent: &str, body: Option<Value>) -> Answer {
    if agent != "claude-code" {
        return json_answer(
            StatusCode::NOT_FOUND,
            &json!({ "error": format!("{agent} does not send its limits") }),
        );
    }
    let Some(rate_limits) = body.filter(Value::is_object) else {
        return json_answer(
            StatusCode::BAD_REQUEST,
            &json!({ "error": "The body must be the rate_limits object" }),
        );
    };
    state.usage.set_limits(agent, claude_limits(&rate_limits));
    json_answer(StatusCode::OK, &json!({ "ok": true }))
}

/// `hookParamsSchema` and `hookQuerySchema`: the agent (1 or more characters) and the event of
/// the query (1 to 64 characters), if it has one.
fn hook_inputs(agent: &str, query: &str) -> Result<Option<String>, ZodError> {
    let mut issues = Issues::default();
    string(
        Some(&json!(agent)),
        &[json!("agent")],
        &[Rule::Min(1)],
        &mut issues,
    );
    let event = query_value(query, "event").and_then(|event| {
        string(
            Some(&event),
            &[json!("event")],
            &[Rule::Min(1), Rule::Max(64)],
            &mut issues,
        )
    });
    issues.into_result(Some(event))
}

/// A header, trimmed; None for none or an empty one.
fn header_text(headers: &HeaderMap, name: &str) -> Option<String> {
    let value = headers
        .get(name.to_ascii_lowercase())?
        .to_str()
        .ok()
        .map(js_trim)?;
    (!value.is_empty()).then(|| value.to_string())
}

/// An agent posts its hook here, with its name in the path. Always answer 200 with an empty
/// object, so a hook that matches no task or changes nothing never shows up as an error in the
/// agent. The hook runs on a blocking thread: it reads and writes the task files.
pub async fn post_hook(
    request: Request<Incoming>,
    state: Arc<AppState>,
    who: Caller,
    agent: String,
    query: String,
) -> Answer {
    let (head, body) = request.into_parts();
    let body = match read_body(&head.headers, body, DEFAULT_BODY_LIMIT).await {
        Ok(body) => body,
        Err(error) => return error.answer(),
    };
    let event = match hook_inputs(&agent, &query) {
        Ok(event) => event,
        Err(error) => return zod_answer(&error),
    };
    let task = header_text(&head.headers, TASK_ID_HEADER);
    let terminal = header_text(&head.headers, TERMINAL_HEADER);
    // Copilot CLI does not name the event in the JSON; its hook command adds it as ?event=.
    let body = match (event, body) {
        (Some(event), Some(Value::Object(mut map))) => {
            map.insert(COPILOT_EVENT_FIELD.into(), Value::String(event));
            Value::Object(map)
        }
        (_, body) => body.unwrap_or(Value::Null),
    };
    let hooks = Arc::clone(&state.hooks);
    let handled = tokio::task::spawn_blocking(move || {
        let terminal = terminal.as_deref();
        match &who {
            // The agent token names its task; the header and the folder count for the user only.
            Caller::Agent(own) => hooks.handle_own(&agent, &body, own, terminal),
            _ => hooks.handle(&agent, &body, task.as_deref(), terminal),
        }
    })
    .await;
    match handled {
        Ok(Ok(_)) => json_answer(StatusCode::OK, &json!({})),
        Ok(Err(error)) => hook_error(&error),
        Err(_) => internal_error(),
    }
}

/// The parent task whose agent acts on its subtask `id`; None: the owner, or the task's own agent.
/// `refusal` let only the agent of the direct parent through.
pub(super) fn parent_of_call(who: &Caller, id: &str) -> Option<String> {
    match who {
        Caller::Agent(own) if own != id => Some(own.clone()),
        _ => None,
    }
}

pub async fn start_agent(
    state: Arc<AppState>,
    id: String,
    body: Option<Value>,
    who: &Caller,
) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let start = match start_body(body.as_ref()) {
        Ok(parsed) => parsed,
        Err(error) => return zod_answer(&error),
    };
    // Checked before anything is done for nothing.
    if let Some(agent) = start.agent.as_ref().filter(|agent| !is_launchable(agent)) {
        return stage_error(&StageError::Agent(AgentError::Unknown(agent.clone())));
    }
    let parent = parent_of_call(who, &id);
    let by = match who {
        Caller::Agent(own) => Some(own.clone()),
        _ => None,
    };
    stage_answer(StatusCode::OK, move || {
        let workspaces = Arc::clone(&state.workspaces);
        let make = || {
            let made = workspaces.create(&id, start.base.as_deref(), start.branch.as_deref());
            if let Err(error) = &made {
                // The failure stays in the task's log, as for a new task's workspace (design 6.6).
                let _ = state
                    .tasks
                    .record_workspace_failure(&id, &error.to_string());
            }
            made.map(|_| ()).map_err(workspace_failure)
        };
        let agent = start.agent.as_deref();
        let pick = Pick {
            agent,
            stage: start.stage.as_deref(),
        };
        let (prompt, by) = (start.prompt.as_deref(), by.as_deref());
        let run = &state.stages.run;
        let started = run.start_by(&id, pick, prompt, Some(&make), by)?;
        let mut answer = json!({ "task": to_value(&started.task) });
        // A prompt for an agent that ran before started nothing: the log has the message instead.
        if let Some(parent) = &parent
            && (started.new_agent || !started.queued)
        {
            note_start(&state.tasks, &id, agent, parent);
        }
        if started.queued {
            answer["queued"] = json!(true);
            if started.new_agent {
                answer["started"] = json!(true);
            }
        } else if state.stages.run.waits_for_setup(&id) {
            answer["waitsForSetup"] = json!(true);
        } else if state.stages.run.waits_for_slot(&id) {
            answer["waitsForSlot"] = json!(true);
        }
        Ok(answer)
    })
    .await
}

/// The agent of Terminal 1 of a done or cancelled task, on its last session.
pub async fn reopen_agent(state: Arc<AppState>, id: String) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    stage_answer(StatusCode::OK, move || {
        let task = state.stages.run.reopen_agent(&id)?;
        Ok(json!({ "task": to_value(&task) }))
    })
    .await
}

/// Puts a prompt in front of the agent of a terminal: wakes it when paused, else pastes it.
pub(crate) fn paste_prompt(
    state: &AppState,
    id: &str,
    terminal: &str,
    text: &str,
) -> StageResult<()> {
    let run = &state.stages.run;
    if !run.wake_paused(id, terminal, text)? {
        // Pasted into a shell, the lines of the comment would run as commands.
        // A fresh look: the person may have started the agent a moment ago.
        if !run.agent_runs_now(id, terminal) {
            return Err(action(format!(
                "No agent runs in the terminal of {id}. Start the agent first"
            )));
        }
        run.refuse_message(id, terminal)?;
        state.terminals.paste(id, text, terminal)?;
    }
    Ok(())
}

/// Refuses a review comment while the agent shows a menu: the Enter after the text would pick an
/// answer. A phone reply does not come here, as it is how a menu is answered there.
pub(crate) fn refuse_open_dialog(state: &AppState, task: &Task) -> StageResult<()> {
    let open = state.hooks.dialog_open(task, MAIN_TERMINAL);
    let open = open.map_err(|error| action(error.to_string()))?;
    let shown = state.terminals.menu(&task.id, MAIN_TERMINAL).is_some();
    // With no agent left there is no menu: `paste_prompt` wakes a paused one, or tells why not.
    if (open || shown) && state.stages.run.agent_runs_now(&task.id, MAIN_TERMINAL) {
        return Err(action(format!(
            "The agent of {} waits on a dialog, so nothing was sent. Answer it in its terminal \
             first. If no dialog is open, type a prompt in that terminal or resume the stage, then \
             send again",
            task.id
        )));
    }
    Ok(())
}

/// A review comment for the agent: pasted into its terminal as the next prompt.
pub async fn message(state: Arc<AppState>, id: String, body: Option<Value>) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let mut issues = Issues::default();
    let text = object(body.as_ref(), &[], &mut issues).and_then(|map| {
        string(
            map.get("text"),
            &[json!("text")],
            &[Rule::Trim, Rule::Min(1), Rule::Max(20_000)],
            &mut issues,
        )
    });
    let text = match issues.into_result(text) {
        Ok(text) => text,
        Err(error) => return zod_answer(&error),
    };
    stage_answer(StatusCode::OK, move || {
        refuse_open_dialog(&state, &state.tasks.get_task(&id)?)?;
        paste_prompt(&state, &id, MAIN_TERMINAL, &text)?;
        let task = state.tasks.record_review_comment(&id, &text)?;
        Ok(json!({ "task": to_value(&task) }))
    })
    .await
}
