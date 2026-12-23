//! `task create`: make the task and, with `--start`, start its agent (design 6.1, 6.5, 6.6).

use natamux_proto::tasks::task::Task;

use crate::command::{Command, NewTask};
use crate::daemon::{ContextBody, CreateTaskRequest, DaemonClient, Transport};
use crate::execute::{Ctx, output, project_of, read_attachments, terminal_of};
use crate::next_steps::{
    Receipt, START_NEXT, START_REFUSED, made_before_next, made_next, waits_next,
};

/// Why `take_parent_agent` stopped the command.
pub(crate) enum NoAgent {
    /// The parent could not be read.
    Failed(String),
    /// The parent has no agent: a usage error.
    Usage(String),
}

/// `--start` with a parent and no `--agent` takes the parent's agent, read before anything is
/// made.
pub(crate) async fn take_parent_agent<T: Transport>(
    command: &mut Command,
    client: &DaemonClient<T>,
) -> Result<(), NoAgent> {
    let Command::TaskCreate(task) = command else {
        return Ok(());
    };
    let (true, None, Some(parent_id)) = (task.start, &task.agent, &task.parent_id) else {
        return Ok(());
    };
    let parent = client.get_task(parent_id).await.map_err(NoAgent::Failed)?;
    let Some(agent) = parent.agent else {
        return Err(NoAgent::Usage(format!(
            "{parent_id} has no agent to copy. Add --agent <name>."
        )));
    };
    task.agent = Some(agent);
    Ok(())
}

/// In Strict mode an agent starts a subtask only with the `subtask.start` grant. Read before the
/// task is made: one that cannot start would stay behind as a draft and hold a place of the cap.
/// Outside a task terminal the caller is the owner, whom no grant holds.
async fn check_start_grant<T: Transport>(cx: &Ctx<'_, T>) -> Result<(), String> {
    if cx.env.trimmed("NATAMUX_TASK_ID").is_none() {
        return Ok(());
    }
    let security = cx.client.security().await?;
    let mut grants = security.value("agentApi.grants").split(", ");
    if security.strict && !grants.any(|grant| grant == "subtask.start") {
        return Err(START_REFUSED.into());
    }
    Ok(())
}

pub(crate) async fn create_task<T: Transport>(
    task: &NewTask,
    cx: &mut Ctx<'_, T>,
) -> Result<(), String> {
    if task.start {
        check_start_grant(cx).await?;
    }
    let attachments = read_attachments(task.attach.as_deref().unwrap_or_default())?;
    // A subtask has no repo of its own unless named: the daemon uses the parent's project.
    let repo = match (&task.repo, &task.parent_id) {
        (Some(repo), _) => Some(Some(repo.clone())),
        (None, None) => Some(project_of(cx.client, cx.env).await?),
        (None, Some(_)) => None,
    };
    // Only the parent's own terminal: a hand terminal of another task is not the maker.
    let terminal = task
        .parent_id
        .as_deref()
        .and_then(|parent| terminal_of(cx.env, parent));
    let request = CreateTaskRequest {
        title: task.title.clone(),
        description: task.description.clone(),
        priority: task.priority.clone(),
        labels: task.labels.clone(),
        agent: task.agent.clone(),
        model: task.model.clone(),
        depends_on: task.depends_on.clone(),
        context: task.context.as_ref().map(|context| ContextBody {
            source: context.source.clone(),
            reference: context.reference.clone(),
        }),
        attachments: (!attachments.is_empty()).then_some(attachments),
        repo,
        parent_id: task.parent_id.clone(),
        stages: task.stages.clone(),
        terminal: terminal.clone(),
        key: task.key.clone(),
    };
    let (created, model_note) = cx.client.create_task(&request).await?;
    let made = terminal.is_some().then(|| made_next(&created.id));
    let mut line = format!("Created {}  {}\n", created.id, created.title);
    if let Some(next) = &made {
        line.push_str(&format!("{next}\n"));
    }
    // On stderr with --json, so stdout stays one JSON value.
    match model_note {
        Some(note) if task.json => cx.io.stderr(&format!("{note}\n")),
        Some(note) => line.push_str(&format!("{note}\n")),
        None => {}
    }
    // The parser and `take_parent_agent` make sure a start has an agent.
    let (true, Some(agent)) = (task.start, task.agent.as_deref()) else {
        let next = made.as_deref();
        let receipt = Receipt {
            task: &created,
            next,
        };
        output(cx.io, task.json, &receipt, || line);
        return Ok(());
    };
    if !task.json {
        cx.io.stdout(&line);
    }
    start_created(&created, agent, terminal.is_some(), task.json, cx).await
}

/// `here`: the notices of the subtask come to this terminal.
async fn start_created<T: Transport>(
    created: &Task,
    agent: &str,
    here: bool,
    json: bool,
    cx: &mut Ctx<'_, T>,
) -> Result<(), String> {
    let id = &created.id;
    // A new task has no workspace: `--key` gave back one that was started, maybe failed since.
    // A repeated create never starts it again.
    if created.workspace.is_some() {
        let next = made_before_next(created);
        print_receipt(created, "", Some(&next), json, cx);
        return Ok(());
    }
    // The daemon makes the workspace from the parent's branch first, then launches.
    let started = cx
        .client
        .start_agent(id, Some(agent), None, None, None)
        .await;
    let and_here = |next: String| {
        if here {
            format!("{next} {START_NEXT}")
        } else {
            next
        }
    };
    match started {
        Ok((started, Some(wait))) => {
            let next = and_here(wait.next(agent, id));
            print_receipt(&started, "", Some(&next), json, cx);
            Ok(())
        }
        Ok((started, None)) => {
            let line = format!("Started {agent} in the terminal of {}\n", started.id);
            print_receipt(&started, &line, here.then_some(START_NEXT), json, cx);
            Ok(())
        }
        // Not a failure: the stage starts once the tasks it depends on are done.
        Err(reason) if reason.starts_with(&format!("{id} waits for ")) => {
            let next = and_here(waits_next(&reason));
            print_receipt(created, "", Some(&next), json, cx);
            Ok(())
        }
        Err(reason) => Err(format!(
            "{id} was made but did not start: {reason}. \
             Start it with natamux agent start {id} --agent {agent}."
        )),
    }
}

/// The task and `next` as JSON, or `line` and then `next` as text.
fn print_receipt<T: Transport>(
    task: &Task,
    line: &str,
    next: Option<&str>,
    json: bool,
    cx: &mut Ctx<'_, T>,
) {
    output(cx.io, json, &Receipt { task, next }, || {
        let next = next.map_or(String::new(), |next| format!("{next}\n"));
        format!("{line}{next}")
    });
}
