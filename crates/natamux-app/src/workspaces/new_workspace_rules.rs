//! Pure rules of the Start a task dialog (`NewWorkspaceDialog.tsx`, `AttachmentField.tsx`,
//! `lib/attachments.ts`): the context sources it offers and their hints, the project and branch
//! it starts from, the request it sends, and the files it takes.

use std::path::PathBuf;
use std::sync::Arc;

use natamux_core::tasks::task::{normalise_labels, split_task_id};
use natamux_core::workspaces::branch_name::branch_name_from;
use natamux_proto::agents::model::{MODEL_NAME_ERROR, is_model_name};
use natamux_proto::projects::repo::{BranchList, ContextSource};
use natamux_proto::tasks::attachments::{AttachmentUpload, attachment_limit_error};
use natamux_proto::tasks::task::TaskContext;
use natamux_proto::workspaces::workspace::NewWorkspaceInput;

use super::workspace_rules::create_blocked_reason;
use crate::sidebar::workspace_groups::DEFAULT_REPO_ID;

/// Where the task's context comes from: a source of the project settings, or any skill the
/// agents have, picked in the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceChoice {
    Project(ContextSource),
    AgentSkill,
}

pub fn manual() -> SourceChoice {
    SourceChoice::Project(ContextSource {
        kind: "manual".into(),
        name: None,
        skill: None,
        agent: None,
        prompt: None,
    })
}

impl SourceChoice {
    /// One of `CONTEXT_SOURCE_TYPES`.
    pub fn kind(&self) -> &str {
        match self {
            SourceChoice::Project(source) => &source.kind,
            SourceChoice::AgentSkill => "skill",
        }
    }

    fn name(&self) -> &str {
        match self {
            SourceChoice::Project(source) => source.name.as_deref().unwrap_or(""),
            SourceChoice::AgentSkill => "",
        }
    }

    /// Two skills or two MCP servers share a type, so their names tell the options apart. The
    /// agent skill's empty name keeps it apart from the skills of the settings.
    pub fn key(&self) -> String {
        match self {
            SourceChoice::AgentSkill => "skill:".into(),
            SourceChoice::Project(source) => match &source.name {
                Some(name) => format!("{}:{name}", source.kind),
                None => source.kind.clone(),
            },
        }
    }

    pub fn label(&self) -> String {
        if *self == SourceChoice::AgentSkill {
            return "An agent skill".into();
        }
        match self.kind() {
            "manual" => "My notes".into(),
            "github-issue" => "A GitHub issue".into(),
            "skill" => format!("{} (skill)", self.name()),
            "mcp" => format!("{} (MCP server)", self.name()),
            other => other.into(),
        }
    }

    /// The skill a source runs. An agent skill runs the one picked, when there is one.
    fn skill_of(&self, skill: &str) -> String {
        match self {
            SourceChoice::Project(_) => self.name().into(),
            SourceChoice::AgentSkill if skill.is_empty() => "picked".into(),
            SourceChoice::AgentSkill => skill.into(),
        }
    }

    /// The line under the Context heading: what becomes the task's context (context.md).
    pub fn context_hint(&self, skill: &str) -> String {
        let reads = match self.kind() {
            "github-issue" => {
                "reads the issue (its title, text, labels and comments) and the files".into()
            }
            "skill" => format!(
                "runs the {} skill on the reference, and reads what it finds and the files",
                self.skill_of(skill)
            ),
            "mcp" => format!(
                "asks the {} MCP server about the reference, and reads what it finds and the files",
                self.name()
            ),
            _ => "reads the title, the notes and the files".to_string(),
        };
        format!("The agent {reads} as the task's context.")
    }

    /// The Reference field's placeholder: what to enter for the source.
    pub fn ref_hint(&self, skill: &str) -> String {
        match self.kind() {
            "github-issue" => {
                "The issue number, such as #42, or its address. Natamux reads the issue from GitHub."
                    .into()
            }
            "skill" if *self == SourceChoice::AgentSkill => format!(
                "The key or address of the record. The {} skill reads it.",
                self.skill_of(skill)
            ),
            "skill" => format!(
                "The key or address of the ticket. The {} skill reads it.",
                self.name()
            ),
            "mcp" => format!(
                "The key or address of the ticket. The agent reads it through the {} MCP server.",
                self.name()
            ),
            _ => String::new(),
        }
    }

    /// The daemon runs the source with this name, not the first one of its type.
    pub fn context(&self, reference: &str, skill: &str) -> TaskContext {
        let reference = reference.trim().to_string();
        match self {
            SourceChoice::AgentSkill => TaskContext {
                source: "skill".into(),
                name: None,
                skill: Some(skill.into()),
                reference,
            },
            SourceChoice::Project(source) => TaskContext {
                source: source.kind.clone(),
                name: source.name.clone(),
                skill: None,
                reference,
            },
        }
    }
}

/// The sources of the "Context from" select: the project's (My notes alone until its settings
/// load), then An agent skill when the agents have a skill.
pub fn source_choices(configured: Option<&[ContextSource]>, has_skills: bool) -> Vec<SourceChoice> {
    let mut choices: Vec<SourceChoice> = match configured {
        Some(sources) => sources.iter().cloned().map(SourceChoice::Project).collect(),
        None => vec![manual()],
    };
    if has_skills {
        choices.push(SourceChoice::AgentSkill);
    }
    choices
}

/// Another project may not offer the source picked in the first one: then My notes.
pub fn pick_source(choices: &[SourceChoice], key: &str) -> SourceChoice {
    choices
        .iter()
        .find(|choice| choice.key() == key)
        .cloned()
        .unwrap_or_else(manual)
}

/// The project the dialog starts in: the one it was opened for, else the first one.
pub fn initial_repo(opened_for: Option<&str>, repo_ids: &[String]) -> String {
    opened_for
        .map(str::to_string)
        .or_else(|| repo_ids.first().cloned())
        .unwrap_or_else(|| DEFAULT_REPO_ID.into())
}

/// The picked project may be gone, or the list was not loaded when the dialog opened. Then the
/// first project stands in.
pub fn shown_repo(picked: &str, repo_ids: &[String]) -> String {
    if repo_ids.iter().any(|id| id == picked) {
        return picked.into();
    }
    repo_ids.first().cloned().unwrap_or_else(|| picked.into())
}

/// Where the workspace starts when no base is sent: the default branch, else the checkout's.
pub fn start_branch(list: Option<&BranchList>) -> Option<String> {
    let list = list?;
    list.default_branch.clone().or_else(|| list.current.clone())
}

/// The base kept after a pick: empty for the start branch, so none is sent.
pub fn base_after_pick(name: &str, start: Option<&str>) -> String {
    if Some(name) == start {
        String::new()
    } else {
        name.into()
    }
}

/// What the user typed and picked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartForm {
    pub title: String,
    pub repo: String,
    /// Empty: the start branch.
    pub base: String,
    /// Empty: the daemon picks the name.
    pub branch: String,
    /// Empty: no agent, a plain terminal.
    pub agent: String,
    /// A two-node task with Context and Agent instead of the project's full pipeline.
    pub single_agent: bool,
    pub notes: String,
    pub reference: String,
    /// The skill picked for An agent skill; empty until one is picked.
    pub skill: String,
    /// "Create a worktree" unchecked: the task works in the project folder, with no base or branch.
    pub no_worktree: bool,
    /// Empty: the agent's own default. The dialog leaves it empty for an agent that takes none.
    pub model: String,
    pub labels: Vec<String>,
}

/// The red line under a model typed with signs a command line must not get. None when empty.
pub fn model_error(model: &str) -> Option<&'static str> {
    let model = model.trim();
    (!model.is_empty() && !is_model_name(model)).then_some(MODEL_NAME_ERROR)
}

/// The Model field's placeholder: an example the picked agent knows.
pub fn model_hint(base: &str) -> String {
    let example = match base {
        "codex" => "gpt-5-codex",
        "gemini" => "gemini-2.5-pro",
        "copilot" => "gpt-5",
        "cursor" => "sonnet-4",
        "opencode" => "anthropic/claude-sonnet-4-5",
        "qwen" => "qwen3-coder-plus",
        "kimi" => "kimi-k2",
        "muse" => "muse-spark-1.2",
        _ => "sonnet",
    };
    format!("Agent default (e.g. {example})")
}

/// Why Start task is off, if it is.
pub fn blocked_reason(form: &StartForm, choice: &SourceChoice) -> Option<&'static str> {
    if form.single_agent && form.agent.is_empty() {
        return Some("Choose an agent for this task flow");
    }
    if let Some(error) = model_error(&form.model) {
        return Some(error);
    }
    let skill = (*choice == SourceChoice::AgentSkill).then_some(form.skill.as_str());
    create_blocked_reason(
        &form.title,
        choice.kind(),
        &form.reference,
        skill,
        Some(&form.agent),
    )
}

/// The branch the field shows while the user has not edited it: the pattern applied to the
/// project's name and the key at the start of the title. None without a key, as the task id is
/// not known yet.
pub fn prefill_branch(pattern: Option<&str>, project: &str, title: &str) -> Option<String> {
    let (id, rest) = split_task_id(title);
    id.map(|id| branch_name_from(pattern, project, &id, &rest))
}

fn filled(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_string())
}

/// The body of `POST /workspaces`. Only notes typed by hand are the task's context; another
/// source brings its own.
pub fn new_workspace_input(
    form: &StartForm,
    choice: &SourceChoice,
    attachments: Vec<AttachmentUpload>,
) -> NewWorkspaceInput {
    let manual = choice.kind() == "manual";
    let worktree = !form.no_worktree;
    NewWorkspaceInput {
        title: form.title.trim().into(),
        repo: Some(form.repo.clone()),
        base: filled(&form.base).filter(|_| worktree),
        branch: filled(form.branch.trim()).filter(|_| worktree),
        agent: filled(&form.agent),
        model: filled(form.model.trim()).filter(|_| !form.agent.is_empty()),
        mode: form.single_agent.then(|| "single-agent".into()),
        prompt: if manual {
            filled(form.notes.trim())
        } else {
            None
        },
        context: (!manual).then(|| choice.context(&form.reference, &form.skill)),
        attachments,
        worktree: form.no_worktree.then_some(false),
        labels: normalise_labels(&form.labels),
    }
}

/// The toast once the daemon made the task: only a worktree has something to prepare.
pub fn made_toast(id: &str, worktree: Option<bool>) -> String {
    if worktree == Some(false) {
        format!("{id} is started in the main checkout.")
    } else {
        format!("{id} is being prepared.")
    }
}

/// What Start task does, in its tooltip.
pub fn start_hint(no_worktree: bool) -> &'static str {
    if no_worktree {
        "A new task in the project folder itself: no worktree, no new branch."
    } else {
        "A new task with its own workspace: a git worktree on a new branch."
    }
}

pub fn start_label(busy: bool) -> &'static str {
    if busy {
        "Starting the task"
    } else {
        "Start task"
    }
}

/// A file picked for the new task. The id keys the row, as two files may share a name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedFile {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub data: FileData,
}

/// Where the bytes of a picked file are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileData {
    /// Read when the task starts.
    Path(PathBuf),
    /// Held in memory: an image from the clipboard, or a dragged screenshot.
    Pasted(Arc<[u8]>),
}

/// `fitAttachments`: splits added files into those that fit next to the ones already picked and
/// the reasons for those over a limit.
pub fn fit_attachments(
    current: &[PickedFile],
    added: Vec<PickedFile>,
) -> (Vec<PickedFile>, Vec<String>) {
    let mut sized: Vec<(String, u64)> = current
        .iter()
        .map(|file| (file.name.clone(), file.size))
        .collect();
    let mut kept = Vec::new();
    let mut refused = Vec::new();
    for file in added {
        sized.push((file.name.clone(), file.size));
        // The files before fit, so an error can only name this one.
        match attachment_limit_error(&sized) {
            Some(reason) => {
                sized.pop();
                refused.push(reason);
            }
            None => kept.push(file),
        }
    }
    (kept, refused)
}

/// `formatBytes` of core, with no decimal from 100 KB (T-0292): "412 KB", "12.4 KB".
pub fn format_bytes(bytes: u64) -> String {
    const MB: u64 = 1_000_000;
    if bytes < 1000 {
        format!("{bytes} B")
    } else if bytes < 100_000 {
        format!("{:.1} KB", bytes as f64 / 1000.0)
    } else if bytes < MB {
        format!("{} KB", bytes / 1000)
    } else {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

// shortcut: a hand-written encoder, as the app does not depend on the base64 crate; use the
// crate if the app ever needs decoding too.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                text.push(char::from(BASE64[((n >> shift) & 63) as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// `readAsUpload` for each file: the daemon takes them as base64 inside the JSON body. Runs off
/// the main thread.
pub fn read_uploads(files: &[PickedFile]) -> Result<Vec<AttachmentUpload>, String> {
    files
        .iter()
        .map(|file| {
            let data = match &file.data {
                FileData::Path(path) => std::fs::read(path)
                    .map(|bytes| base64_encode(&bytes))
                    .map_err(|_| format!("Could not read {}", file.name))?,
                FileData::Pasted(bytes) => base64_encode(bytes),
            };
            Ok(AttachmentUpload {
                name: file.name.clone(),
                data,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "new_workspace_rules_tests.rs"]
mod tests;
