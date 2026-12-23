//! The `task` commands of the command line: create, list, show, edit and link. tell, cancel and
//! back are in `subtask_command.rs`, search in `search_command.rs`.

use natamux_proto::tasks::task::TASK_STATES;

use crate::command::{
    Command, Line, NewTask, TaskChanges, UsageError, context_option, no_extra_arguments, one_of,
    repo_id, task_id, task_ids, usage,
};

pub(crate) fn task_command(line: &Line) -> Result<Command, UsageError> {
    match line.second {
        Some("create") => task_create(line),
        Some("link") => task_link(line),
        Some("list") => {
            no_extra_arguments(line.rest)?;
            Ok(Command::TaskList {
                state: line
                    .values
                    .text("state")
                    .map(|state| one_of(state, &TASK_STATES, "--state"))
                    .transpose()?,
                parent_id: parent_id(line)?,
                json: line.json,
            })
        }
        Some("search") => crate::search_command::search_command(line),
        Some("show") => {
            no_extra_arguments(line.after_first)?;
            Ok(Command::TaskShow {
                id: line.first().map(|id| task_id(Some(id))).transpose()?,
                json: line.json,
            })
        }
        Some("edit") => task_edit(line),
        Some("tell") => crate::subtask_command::tell_command(line),
        Some("cancel") => crate::subtask_command::cancel_command(line),
        Some("back") => crate::subtask_command::back_command(line),
        _ => usage(format!(
            "Unknown task command \"{}\". Use create, list, search, show, edit, link, tell, \
             cancel or back",
            line.second.unwrap_or_default()
        )),
    }
}

fn parent_id(line: &Line) -> Result<Option<String>, UsageError> {
    let parent = line.values.text("parent");
    parent.map(|id| task_id(Some(id))).transpose()
}

fn task_create(line: &Line) -> Result<Command, UsageError> {
    let title = line.rest.join(" ").trim().to_string();
    if title.is_empty() {
        return usage("A title is required: natamux task create \"Fix the bug\"");
    }
    let values = line.values;
    // Without a parent there is no agent to copy (design 6.5).
    let start = values.flag("start");
    if start && values.text("parent").is_none() && values.text("agent").is_none() {
        return usage("Add --agent <name> to start a task that has no parent.");
    }
    let key = line.text("key").map(|key| key.trim().to_string());
    if key.is_some() && values.text("parent").is_none() {
        return usage("--key needs --parent: it names a subtask of that task.");
    }
    Ok(Command::TaskCreate(NewTask {
        title,
        description: line.text("description"),
        priority: line.priority()?,
        labels: values.texts("label").unwrap_or_default().to_vec(),
        agent: line.text("agent"),
        model: line.text("model"),
        depends_on: task_ids(values.texts("depends-on").unwrap_or_default())?,
        context: values.text("context").map(context_option).transpose()?,
        repo: values.text("repo").map(repo_id).transpose()?,
        parent_id: parent_id(line)?,
        attach: values.texts("attach").map(<[String]>::to_vec),
        json: line.json,
        start,
        stages: values.text("stages").map(stage_ids).transpose()?,
        key,
    }))
}

/// `--stages implement,agent-review`.
fn stage_ids(value: &str) -> Result<Vec<String>, UsageError> {
    let ids: Vec<String> = value.split(',').map(|id| id.trim().to_string()).collect();
    if ids.iter().any(String::is_empty) {
        return usage("Give stage ids: --stages implement,agent-review");
    }
    Ok(ids)
}

fn task_link(line: &Line) -> Result<Command, UsageError> {
    no_extra_arguments(line.after_first)?;
    let (Some(key), Some(url)) = (line.values.text("issue"), line.values.text("url")) else {
        return usage(
            "Give the issue and its address: natamux task link T-42 --issue ABC-123 --url https://…",
        );
    };
    let id = task_id(line.first())?;
    let provider = match line.values.text("provider") {
        Some(provider) => provider,
        None if url.contains("github.com") => "github",
        None => "tracker",
    };
    Ok(Command::TaskLink {
        id,
        provider: provider.to_string(),
        key: key.to_string(),
        url: url.to_string(),
        json: line.json,
    })
}

fn task_edit(line: &Line) -> Result<Command, UsageError> {
    no_extra_arguments(line.after_first)?;
    let values = line.values;
    let changes = TaskChanges {
        title: line.text("title"),
        description: line.text("description"),
        priority: line.priority()?,
        labels: values.texts("label").map(<[String]>::to_vec),
        depends_on: values.texts("depends-on").map(task_ids).transpose()?,
    };
    if changes == TaskChanges::default() {
        return usage(
            "Nothing to change. Use --title, --description, --priority, --label or --depends-on",
        );
    }
    Ok(Command::TaskEdit {
        id: task_id(line.first())?,
        changes,
        json: line.json,
    })
}
