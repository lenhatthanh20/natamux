//! `stage-context.ts`: the context stage reads the task's context from its source into the
//! stage file.

use natamux_agents::skill_resolve::{SkillResolution, resolve_skill};
use natamux_proto::projects::repo::ContextSource;
use natamux_proto::stages::schema::Stage;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::files::{read_stage_file, working_dir, write_stage_file};
use natamux_stages::issue::{GhIssue, issue_context, parse_issue_ref};
use natamux_stages::prompts::{context_prompt, manual_context, with_parent_section};
use natamux_stages::subtasks_section::{
    has_section, names_subtask, replace_section, subtasks_section,
};
use natamux_store::attachments::{list_attachments, with_attachment_section};
use serde_json::{Map, json};

use crate::shared::event_bus::DaemonMessage;
use crate::stages::errors::{StageError, StageResult, action};
use crate::stages::launcher::Prompt;
use crate::stages::run::{EventInput, StageRun};

/// The parent's file that holds the `## Subtasks` section.
const CONTEXT_FILE: &str = "context.md";

fn source(kind: &str, name: Option<&str>, skill: Option<&str>) -> ContextSource {
    ContextSource {
        kind: kind.into(),
        name: name.map(str::to_string),
        skill: skill.map(str::to_string),
        agent: None,
        prompt: None,
    }
}

fn is_agent_source(source: &ContextSource) -> bool {
    source.kind == "skill" || source.kind == "mcp"
}

impl StageRun {
    fn source_of(&self, task: &Task) -> ContextSource {
        let context = task.context.as_ref();
        let kind = context.map_or("manual", |context| context.source.as_str());
        let skill = context.and_then(|context| context.skill.as_deref());
        if let (true, Some(skill)) = (kind == "skill", skill.filter(|skill| !skill.is_empty())) {
            return source("skill", Some(skill), Some(skill));
        }
        let name = context.and_then(|context| context.name.as_deref());
        let offered: Vec<ContextSource> = self
            .settings(task)
            .context
            .sources
            .into_iter()
            .filter(|source| source.kind == kind)
            .collect();
        // A task from before names were sent, or one whose source was renamed, takes the first.
        let configured = offered
            .iter()
            .find(|source| source.name.is_some() && source.name.as_deref() == name)
            .or_else(|| offered.first())
            .cloned();
        configured.unwrap_or_else(|| {
            if kind == "skill" || kind == "mcp" {
                source("manual", None, None)
            } else {
                source(kind, None, None)
            }
        })
    }

    pub fn start_context(&self, task: &Task, stage: &Stage) -> StageResult<()> {
        let source = self.source_of(task);
        if is_agent_source(&source) {
            return self.start_context_agent(task, stage, source);
        }
        self.fetch_context(task, stage, &source)
    }

    /// An agent reads the context with the skill or the MCP server of the source.
    fn start_context_agent(
        &self,
        task: &Task,
        stage: &Stage,
        source: ContextSource,
    ) -> StageResult<()> {
        let attachments = list_attachments(self.data_dir(), &task.id).unwrap_or_default();
        let run = self.weak();
        let owned = task.clone();
        let prompt_for = Box::new(move |agent: &str| {
            let Some(run) = run.upgrade() else {
                return Prompt::default();
            };
            let skill = source
                .skill
                .as_deref()
                .filter(|_| source.kind == "skill")
                .map(|name| resolve_skill(name, &run.skill_context(&owned, agent)));
            let missing = match (&skill, &source.skill) {
                (Some(SkillResolution::Missing), Some(name)) => vec![name.clone()],
                _ => Vec::new(),
            };
            Prompt {
                text: context_prompt(&source, &owned, &attachments, skill.as_ref()),
                missing,
                workflow: false,
            }
        });
        self.start_agent(task, stage, prompt_for, false)
    }

    /// The daemon writes the context of the issue, or of the task itself, then checks it.
    fn fetch_context(&self, task: &Task, stage: &Stage, source: &ContextSource) -> StageResult<()> {
        let mut extra = Map::new();
        extra.insert("source".into(), json!(source.kind));
        if !self.mark_started(task, stage, extra)? {
            return Ok(());
        }
        if let Err(error) = self.write_context(task, stage, source) {
            return self.fail_stage(&task.id, &stage.id, &error.to_string());
        }
        self.record(
            &task.id,
            "context.fetched",
            json!({ "stage": stage.id, "source": source.kind }),
        )?;
        self.report_and_check(&task.id, &stage.id, "system", None)?;
        // A context of the task's own title and description holds nothing new to read. Waiting
        // for approval would put every new backlog task in Needs you.
        let now = self.task(&task.id)?;
        if source.kind == "manual" && now.stage == stage.id && now.state == TaskState::Review {
            let input = EventInput::new("system", "stage.passed", json!({ "stage": stage.id }));
            self.apply_ending(&task.id, input)?;
        }
        Ok(())
    }

    fn write_context(&self, task: &Task, stage: &Stage, source: &ContextSource) -> StageResult<()> {
        let output = stage.output.as_deref().unwrap_or("context.md");
        let own = if source.kind == "github-issue" {
            self.read_issue(task)?
        } else {
            manual_context(task)
        };
        let text = match &task.parent_id {
            None => own,
            Some(parent_id) => {
                let parent = self.task(parent_id)?;
                let folder = working_dir(self.data_dir(), &parent.id, parent.workspace.as_deref());
                with_parent_section(&own, &parent, &folder.to_string_lossy())
            }
        };
        let attachments = list_attachments(self.data_dir(), &task.id).unwrap_or_default();
        // The task may have got its workspace while the issue was read: write where it is now.
        let now = self.task(&task.id)?;
        let subtasks = self.subtasks_of(&now.id);
        // Held to the end of the section rewrite, so a refresh on another thread never writes
        // back the file from before this one.
        let _lock = self.context_lock();
        write_stage_file(
            self.data_dir(),
            &now.id,
            now.workspace.as_deref(),
            output,
            &with_attachment_section(&text, &attachments),
        )
        .map_err(|error| StageError::File(error.to_string()))?;
        // The new file has no `## Subtasks` section of a parent: write it again.
        self.rewrite_section(&now, &subtasks);
        Ok(())
    }

    /// A new workspace shows on the task before the `workspace.created` listener has copied the
    /// stage files there. A check in between would miss the context the daemon wrote before.
    pub(crate) fn bring_context(&self, task: &Task, output: &str) {
        // A file an agent has to write is never taken from an earlier round.
        if task.workspace.is_none() || self.is_agent_context(task) {
            return;
        }
        let (id, workspace) = (task.id.as_str(), task.workspace.as_deref());
        let _lock = self.context_lock();
        let Ok(None) = read_stage_file(self.data_dir(), id, workspace, output) else {
            return;
        };
        let Ok(Some(text)) = read_stage_file(self.data_dir(), id, None, output) else {
            return;
        };
        if let Err(error) = write_stage_file(self.data_dir(), id, workspace, output, &text) {
            eprintln!("Could not bring the context of {id} to its workspace: {error}");
        }
    }

    fn read_issue(&self, task: &Task) -> StageResult<String> {
        let reference = task
            .context
            .as_ref()
            .and_then(|context| parse_issue_ref(&context.reference))
            .or_else(|| {
                task.issue
                    .as_ref()
                    .filter(|issue| issue.provider == "github")
                    .and_then(|issue| parse_issue_ref(&issue.key))
            })
            .ok_or_else(|| {
                action("Give the issue number, such as #42, to read the context from")
            })?;
        // An address of another repository reads that repository's issue, not the same number.
        let mut args = vec![
            "issue".to_string(),
            "view".into(),
            reference.number.to_string(),
        ];
        if let Some(repo) = &reference.repo {
            args.extend(["--repo".to_string(), repo.clone()]);
        }
        args.extend([
            "--json".to_string(),
            "number,title,body,url,labels,comments".into(),
        ]);
        let output = (self.options.gh)(&self.repo_path(task), &args)
            .map_err(|error| action(error.message))?;
        let issue = GhIssue::from_json(&output)
            .ok_or_else(|| action("gh gave an answer that is not an issue"))?;
        let linked = self.task(&task.id)?.issue.is_some();
        if let (false, Some(url)) = (linked, issue.url.as_deref().filter(|url| !url.is_empty())) {
            let number = issue.number.unwrap_or(reference.number);
            let key = match &reference.slug {
                Some(slug) => format!("{slug}#{number}"),
                None => format!("#{number}"),
            };
            let link = json!({ "provider": "github", "key": key, "url": url });
            self.options.tasks.link_issue(&task.id, &link, "system")?;
            self.options.bus.deliver_all();
        }
        Ok(issue_context(&issue))
    }

    pub fn is_agent_context(&self, task: &Task) -> bool {
        is_agent_source(&self.source_of(task))
    }
}

/// The parent's `## Subtasks` section (docs/design-delegation.md, section 7). File errors are
/// logged, never raised: the section must not stop any task.
impl StageRun {
    /// Rewrites the section of every parent this change may touch.
    pub(crate) fn refresh_for(&self, message: &DaemonMessage) {
        match message {
            // `TaskChanged`: the checks of a pull request may change with no event.
            DaemonMessage::TaskCreated { task } | DaemonMessage::TaskChanged { task } => {
                self.refresh_parent_of(task);
            }
            // Not only accepted ones: a refused `pr.merged` still sets the PR status.
            DaemonMessage::TaskUpdated { task, event, .. } => {
                self.refresh_parent_of(task);
                if event.kind == "task.edited" {
                    self.refresh_naming(&task.id);
                }
            }
            DaemonMessage::TaskDeleted { task_id } => self.refresh_naming(task_id),
            _ => {}
        }
    }

    fn refresh_parent_of(&self, task: &Task) {
        if let Some(parent_id) = &task.parent_id {
            self.refresh_subtasks(parent_id);
        }
    }

    pub(crate) fn refresh_subtasks(&self, parent_id: &str) {
        let Ok(parent) = self.task(parent_id) else {
            return;
        };
        let subtasks = self.subtasks_of(parent_id);
        let _lock = self.context_lock();
        self.rewrite_section(&parent, &subtasks);
    }

    /// For a task that may have left its parent (deleted, or `parentId` edited away): every
    /// parent whose section still lists it. Both are rare, so reading each file is fine.
    fn refresh_naming(&self, id: &str) {
        for parent in self.all_tasks() {
            if parent.parent_id.is_none()
                && self
                    .read_context(&parent)
                    .is_some_and(|text| names_subtask(&text, id))
            {
                self.refresh_subtasks(&parent.id);
            }
        }
    }

    fn read_context(&self, parent: &Task) -> Option<String> {
        let workspace = parent.workspace.as_deref();
        read_stage_file(self.data_dir(), &parent.id, workspace, CONTEXT_FILE)
            .map_err(|error| eprintln!("Could not read the context of {}: {error}", parent.id))
            .ok()
            .flatten()
    }

    fn subtasks_of(&self, parent_id: &str) -> Vec<Task> {
        self.all_tasks()
            .into_iter()
            .filter(|task| task.parent_id.as_deref() == Some(parent_id))
            .collect()
    }

    /// Call with `context_lock` held, and no task service call inside: each one sends the
    /// queued messages, which would come back here on this thread. Writes only on a change.
    fn rewrite_section(&self, parent: &Task, subtasks: &[Task]) {
        let (id, workspace) = (parent.id.as_str(), parent.workspace.as_deref());
        let old = match read_stage_file(self.data_dir(), id, workspace, CONTEXT_FILE) {
            Ok(old) => old,
            Err(error) => {
                eprintln!("Could not read the context of {id}: {error}");
                return;
            }
        };
        // A task that never had a subtask never gets a section.
        if subtasks.is_empty() && !old.as_deref().is_some_and(has_section) {
            return;
        }
        let old = old.unwrap_or_default();
        let new = replace_section(&old, &subtasks_section(subtasks));
        if new == old {
            return;
        }
        if let Err(error) = write_stage_file(self.data_dir(), id, workspace, CONTEXT_FILE, &new) {
            eprintln!("Could not write the subtasks of {id}: {error}");
        }
    }
}
