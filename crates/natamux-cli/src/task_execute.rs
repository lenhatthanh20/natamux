//! `task create`: make the task and, with `--start`, start its agent (design 6.1, 6.5, 6.6).

use crate::command::{Command, NewTask};
use crate::daemon::{ContextBody, CreateTaskRequest, DaemonClient, Transport};
use crate::execute::{Ctx, output, project_of, read_attachments, terminal_of};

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

pub(crate) async fn create_task<T: Transport>(
    task: &NewTask,
    cx: &mut Ctx<'_, T>,
) -> Result<(), String> {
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
    };
    let created = cx.client.create_task(&request).await?;
    let mut line = format!("Created {}  {}\n", created.id, created.title);
    if terminal.is_some() {
        line.push_str(&format!(
            "Notices for {} come to this terminal. \
             Run natamux done only after your subtasks are done or cancelled.\n",
            created.id
        ));
    }
    // The parser and `take_parent_agent` make sure a start has an agent.
    let (true, Some(agent)) = (task.start, task.agent.as_deref()) else {
        output(cx.io, task.json, &created, || line);
        return Ok(());
    };
    if !task.json {
        cx.io.stdout(&line);
    }
    let id = &created.id;
    // The daemon makes the workspace from the parent's branch first, then launches.
    let started = cx
        .client
        .start_agent(id, agent, None, None, None)
        .await
        .map_err(|reason| {
            format!(
                "{id} was made but did not start: {reason}. \
                 Start it with natamux agent start {id} --agent {agent}."
            )
        })?;
    output(cx.io, task.json, &started, || {
        format!("Started {agent} in the terminal of {}\n", started.id)
    });
    Ok(())
}
