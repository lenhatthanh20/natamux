//! The hook files of `packages/daemon/src/agents/agent-launch.ts`: what each agent reads so it
//! reports to the daemon, and writing them into a workspace without touching the user's own.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use natamux_core::js::js_trim;
use natamux_core::json::{parse_js, to_js_string_pretty};
use natamux_core::workspaces::safe_write::write_inside;
use natamux_proto::agents::claude_code::{
    STATUS_LINE_ARG, TASK_ID_HEADER, claude_code_hook_events, is_natamux_status_line,
};
use serde_json::{Map, Value, json};

use crate::hook_rules::{self, COPILOT_EVENTS};
use crate::launch::HOOK;

/// Codex takes hooks for one session as `-c` overrides (see `codex_hook_args`).
pub(crate) const CODEX_EVENTS: [&str; 6] = [
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PermissionRequest",
    "Stop",
    "Interrupt",
];

/// The TOML value of one event's hooks.
pub(crate) fn codex_hook_value(event: &str) -> String {
    let tools = ["PreToolUse", "PostToolUse", "PermissionRequest"];
    let matcher = if tools.contains(&event) {
        "matcher=\"*\","
    } else {
        ""
    };
    format!("[{{{matcher}hooks=[{{type=\"command\",command=\"{HOOK} codex\",timeout=5}}]}}]")
}

/// The first line of the Codex project config Natamux writes; a file without it is the user's.
const CODEX_FILE_MARK: &str = "# Natamux hooks: Natamux writes this file again.";

/// The same hooks as `codex_hook_args`, for a Codex started by hand. Codex reads it only in a
/// folder it trusts. A Codex that Natamux starts gets them again with `-c`, which replaces each
/// key, so every hook runs once.
pub fn codex_hook_file() -> String {
    let mut lines = vec![CODEX_FILE_MARK.to_string(), "[hooks]".to_string()];
    lines.extend(
        CODEX_EVENTS
            .iter()
            .map(|event| format!("{event} = {}", codex_hook_value(event))),
    );
    format!("{}\n", lines.join("\n"))
}

fn events_object(events: &[&str], handler: impl Fn(&str) -> Value) -> Value {
    let map: Map<String, Value> = events
        .iter()
        .map(|event| ((*event).to_string(), handler(event)))
        .collect();
    Value::Object(map)
}

/// Gemini CLI reads these as its system settings when `GEMINI_CLI_SYSTEM_SETTINGS_PATH` names the
/// file, so the user's own settings stay as they are. Its timeouts are in milliseconds.
pub fn gemini_hook_settings() -> Value {
    let hook = json!({
        "type": "command", "name": "natamux", "command": format!("{HOOK} gemini"), "timeout": 5000,
    });
    let events = [
        "BeforeAgent",
        "BeforeTool",
        "AfterTool",
        "Notification",
        "AfterAgent",
    ];
    json!({
        // Inline, so its output goes into the terminal history. System settings win over the user's.
        "ui": { "useAlternateBuffer": false },
        "hooks": events_object(&events, |event| {
            if event.ends_with("Tool") {
                json!([{ "matcher": ".*", "hooks": [hook.clone()] }])
            } else {
                json!([{ "hooks": [hook.clone()] }])
            }
        }),
    })
}

/// Claude Code's hooks for a Claude Code started by hand. Commands, not the `http` hooks of
/// `--settings`: Copilot CLI reads this file too and refuses an `http` hook on loopback.
pub fn claude_code_hook_file(interrupt: bool) -> Value {
    let hook = json!({ "type": "command", "command": format!("{HOOK} claude-code"), "timeout": 5 });
    let entry = json!([{ "hooks": [hook] }]);
    json!({ "hooks": events_object(claude_code_hook_events(interrupt), |_| entry.clone()) })
}

/// The status line of a Claude Code that Natamux starts. By the app's own path when the daemon
/// knows it (`NATAMUX_BIN_DIR`), so it runs without `natamux` on the PATH.
pub fn claude_code_status_line(bin_dir: Option<&str>) -> Value {
    let command = match bin_dir.map(str::trim).filter(|dir| !dir.is_empty()) {
        Some(dir) => format!(
            "\"{}\" {STATUS_LINE_ARG}",
            Path::new(dir).join("natamux").display()
        ),
        None => format!("natamux {STATUS_LINE_ARG}"),
    };
    json!({ "type": "command", "command": command })
}

/// `NATAMUX_BIN_DIR` of the daemon, which the app sets.
fn bin_dir() -> Option<String> {
    std::env::var("NATAMUX_BIN_DIR").ok()
}

/// The workspace file of Claude Code: its hooks and Natamux's status line.
pub fn claude_code_workspace_settings(bin_dir: Option<&str>, interrupt: bool) -> Value {
    let mut settings = claude_code_hook_file(interrupt);
    settings["statusLine"] = claude_code_status_line(bin_dir);
    settings
}

pub fn copilot_hook_file() -> Value {
    json!({
        "version": 1,
        "hooks": events_object(&COPILOT_EVENTS, |event| {
            let command = format!("{HOOK} copilot {event}");
            json!([{ "type": "command", "bash": command, "powershell": command, "timeoutSec": 5 }])
        }),
    })
}

/// The Cursor CLI sends fewer events than the editor; the ones it does not send cost nothing.
const CURSOR_EVENTS: [&str; 8] = [
    "beforeSubmitPrompt",
    "preToolUse",
    "postToolUse",
    "postToolUseFailure",
    "beforeShellExecution",
    "afterShellExecution",
    "afterFileEdit",
    "stop",
];

pub fn cursor_hook_file() -> Value {
    json!({
        "version": 1,
        "hooks": events_object(&CURSOR_EVENTS, |_| {
            json!([{ "command": format!("{HOOK} cursor"), "timeout": 5 }])
        }),
    })
}

/// Qwen Code's project settings. Its timeout is in milliseconds, as in Gemini CLI, which it forks.
pub fn qwen_hook_settings() -> Value {
    let hook = json!({
        "type": "command", "name": "natamux", "command": format!("{HOOK} qwen"), "timeout": 5000,
    });
    let events = [
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "PostToolUseFailure",
        "PermissionRequest",
        "Notification",
        "Stop",
        "StopFailure",
    ];
    json!({ "hooks": events_object(&events, |_| json!([{ "hooks": [hook.clone()] }])) })
}

/// Droid's `.factory/hooks.json` holds the events at the top, with no `hooks` key. Only its tool
/// events take a matcher. Timeouts are in seconds.
pub fn droid_hook_file() -> Value {
    let hook = json!({ "type": "command", "command": format!("{HOOK} droid"), "timeout": 5 });
    let events = [
        "UserPromptSubmit",
        "PreToolUse",
        "PostToolUse",
        "Notification",
        "Stop",
    ];
    events_object(&events, |event| {
        if event.ends_with("ToolUse") {
            json!([{ "matcher": "*", "hooks": [hook.clone()] }])
        } else {
            json!([{ "hooks": [hook.clone()] }])
        }
    })
}

/// The first line of the OpenCode plugin Natamux writes; a file without it is the user's.
const OPENCODE_FILE_MARK: &str = "// Natamux hooks: Natamux writes this file again.";

/// The OpenCode plugin. Each hook runs `natamux hook opencode <event>` with a JSON body (see
/// `hooks::opencode`). It never throws and never waits: a failed hook must not stop OpenCode.
pub fn opencode_plugin() -> String {
    format!("{OPENCODE_FILE_MARK}\n{OPENCODE_PLUGIN_BODY}")
}

const OPENCODE_PLUGIN_BODY: &str = r#"const EVENTS = {
  "permission.asked": "permissionAsked",
  "permission.v2.asked": "permissionV2Asked",
  "session.idle": "sessionIdle",
  "session.error": "sessionError",
};

const send = async (name, body) => {
  try {
    if (!process.env.NATAMUX_TOKEN) return;
    const args = ["natamux", "hook", "opencode", name];
    const text = JSON.stringify(body);
    if (globalThis.Bun) {
      Bun.spawn(args, { stdin: new Blob([text]), stdout: "ignore", stderr: "ignore" });
      return;
    }
    const { spawn } = await import("node:child_process");
    const child = spawn(args[0], args.slice(1), { stdio: ["pipe", "ignore", "ignore"] });
    child.on("error", () => {});
    child.stdin.on("error", () => {});
    child.stdin.end(text);
  } catch {}
};

const message = (error) => {
  const text = error?.data?.message ?? error?.message ?? error?.name;
  return typeof text === "string" ? text : undefined;
};

export const NatamuxPlugin = async (ctx) => {
  const cwd = ctx?.directory ?? ctx?.worktree;
  return {
    "chat.message": async (input) => {
      await send("chatMessage", { sessionID: input?.sessionID, cwd });
    },
    "tool.execute.before": async (input, output) => {
      await send("toolBefore", { sessionID: input?.sessionID, cwd, tool: input?.tool, args: output?.args });
    },
    "tool.execute.after": async (input) => {
      await send("toolAfter", { sessionID: input?.sessionID, cwd, tool: input?.tool, args: input?.args });
    },
    event: async ({ event }) => {
      const name = EVENTS[event?.type];
      if (!name) return;
      const props = event.properties ?? {};
      await send(name, { sessionID: props.sessionID, cwd, error: message(props.error) });
    },
  };
};
"#;

/// A file an agent reads from the workspace, so an agent the user starts by hand reports too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceFile {
    pub path: &'static str,
    pub content: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct WorkspaceHooks {
    /// Only the daemon writes Claude Code's file: a start with it gets no `--settings`.
    pub claude_code: bool,
    /// Whether that Claude Code knows the `Interrupt` hook (`claude_version`).
    pub interrupt: bool,
}

/// `JSON.stringify(value, null, 2)` and a line break: the text of a hook file.
pub fn hook_file_text_of(value: &Value) -> String {
    format!("{}\n", to_js_string_pretty(value))
}

/// The hook file of an agent, if it has one for these options.
pub fn workspace_file(agent: &str, hooks: WorkspaceHooks) -> Option<WorkspaceFile> {
    // The launch of Claude Code and of Gemini leaves out its own copy when this file is in place
    // (see `launch_command`).
    let (path, content) = match agent {
        "claude-code" if hooks.claude_code => (
            ".claude/settings.local.json",
            hook_file_text_of(&claude_code_workspace_settings(
                bin_dir().as_deref(),
                hooks.interrupt,
            )),
        ),
        "gemini" => (
            ".gemini/settings.json",
            hook_file_text_of(&gemini_hook_settings()),
        ),
        "codex" => (".codex/config.toml", codex_hook_file()),
        "copilot" => (
            ".github/hooks/natamux.json",
            hook_file_text_of(&copilot_hook_file()),
        ),
        "cursor" => (".cursor/hooks.json", hook_file_text_of(&cursor_hook_file())),
        "qwen" => (
            ".qwen/settings.json",
            hook_file_text_of(&qwen_hook_settings()),
        ),
        "droid" => (".factory/hooks.json", hook_file_text_of(&droid_hook_file())),
        "opencode" => (".opencode/plugins/natamux.js", opencode_plugin()),
        _ => return None,
    };
    Some(WorkspaceFile { path, content })
}

/// One hook handler of Natamux's: a command that runs `natamux hook`, or Claude Code's http hook,
/// which names the task in a header. Cursor names a command `command`; Copilot `bash` and
/// `powershell`.
pub fn is_natamux_hook(hook: &Value) -> bool {
    let Some(map) = hook.as_object() else {
        return false;
    };
    if let Some(url) = map.get("url") {
        return url.is_string()
            && map
                .get("headers")
                .and_then(Value::as_object)
                .is_some_and(|headers| headers.contains_key(TASK_ID_HEADER));
    }
    let commands: Vec<&Value> = ["command", "bash", "powershell"]
        .iter()
        .filter_map(|key| map.get(*key))
        .collect();
    !commands.is_empty()
        && commands
            .iter()
            .all(|each| each.as_str().is_some_and(hook_rules::is_hook_command))
}

/// The JSON of a hook file that holds Natamux's hooks only, so writing them again loses no hook
/// of the user's. None for any other file, also one with a top-level key Natamux never writes.
/// Claude Code and Gemini put the handlers of an event in `hooks`.
pub fn natamux_hook_json(text: &str) -> Option<Map<String, Value>> {
    let Value::Object(parsed) = parse_js(text).ok()? else {
        return None;
    };
    let foreign_key = parsed
        .keys()
        .any(|key| !hook_rules::HOOK_FILE_KEYS.contains(&key.as_str()));
    if parsed.contains_key("hooks") && foreign_key {
        return None;
    }
    // Droid's file has the events at the top, all lists; any other file needs a `hooks` key.
    let hooks = match parsed.get("hooks") {
        Some(Value::Object(hooks)) => hooks,
        None if !parsed.is_empty() && parsed.values().all(Value::is_array) => &parsed,
        _ => return None,
    };
    let mut handlers: Vec<&Value> = Vec::new();
    for value in hooks.values() {
        let entries: Vec<&Value> = match value {
            Value::Array(items) => items.iter().collect(),
            other => vec![other],
        };
        for entry in entries {
            match entry.get("hooks") {
                Some(Value::Array(inner)) if entry.is_object() => handlers.extend(inner),
                _ => handlers.push(entry),
            }
        }
    }
    (!handlers.is_empty() && handlers.iter().all(|hook| is_natamux_hook(hook))).then_some(parsed)
}

/// The text to write over `current`, or None to leave a file of the user's alone.
pub fn hook_file_text(file: &WorkspaceFile, current: &str) -> Option<String> {
    if current == file.content {
        return Some(current.to_string());
    }
    let mark = match file.path {
        path if path.ends_with(".toml") => Some(CODEX_FILE_MARK),
        path if path.ends_with(".js") => Some(OPENCODE_FILE_MARK),
        _ => None,
    };
    if let Some(mark) = mark {
        return current.starts_with(mark).then(|| file.content.clone());
    }
    let mut merged = natamux_hook_json(current)?;
    let Value::Object(new) = parse_js(&file.content).ok()? else {
        return None;
    };
    // A spread: keys of the file keep their place, the new values win. A status line of the
    // user's own stays: theirs, not Natamux's, is what they see.
    let users_line = merged
        .get("statusLine")
        .is_some_and(|line| !is_natamux_status_line(line));
    for (key, value) in new {
        if !(key == "statusLine" && users_line) {
            merged.insert(key, value);
        }
    }
    Some(hook_file_text_of(&Value::Object(merged)))
}

/// Writes the agent's hook file into the workspace and keeps it out of git. A file with a hook of
/// the user's own at that place is left alone: the agent then runs without Natamux's hooks, and
/// its terminal still shows that it works. Returns whether Natamux's hooks are in place.
pub fn prepare_workspace(agent: &str, workspace: &Path, hooks: WorkspaceHooks) -> bool {
    let Some(file) = workspace_file(agent, hooks) else {
        return false;
    };
    let target = workspace.join(file.path);
    // A link is never followed (the repo may point it outside); a tracked file stays the repo's.
    let text = match fs::symlink_metadata(&target) {
        Ok(meta) if meta.file_type().is_symlink() => return false,
        Ok(_) => match fs::read(&target) {
            Ok(bytes) if bytes == file.content.as_bytes() => Some(file.content.clone()),
            Ok(_) if hook_rules::is_tracked(workspace, file.path) => None,
            Ok(bytes) => hook_file_text(&file, &String::from_utf8_lossy(&bytes)),
            Err(_) => return false,
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Some(file.content.clone()),
        Err(_) => return false,
    };
    let Some(text) = text else {
        return false;
    };
    // A folder that cannot be written: the agent still starts, followed by its terminal only.
    if write_inside(workspace, Path::new(file.path), text.as_bytes()).is_err() {
        return false;
    }
    exclude_from_git(workspace, &format!("/{}", file.path));
    true
}

/// The hook files of `agents` (see `agents_to_hook`), so one of them that the user starts by hand
/// in any shell reports to the daemon too.
pub fn prepare_agent_hooks(workspace: &Path, agents: &[&str], hooks: WorkspaceHooks) {
    for agent in agents {
        prepare_workspace(agent, workspace, hooks);
    }
}

/// Adds a line to the repository's own ignore list, which all its worktrees share. Not a git
/// worktree, or any failure: there is nothing to do.
pub fn exclude_from_git(worktree: &Path, line: &str) {
    let _ = try_exclude(worktree, line);
}

fn try_exclude(worktree: &Path, line: &str) -> std::io::Result<()> {
    // An isolated worktree's `.git` file is the agent's: only the checked shared folder counts.
    if let Some((_, checked)) = natamux_core::security::pinned_git_dirs(worktree) {
        let Some((_, common)) = checked else {
            return Ok(());
        };
        return add_exclude_line(worktree, &common, line);
    }
    if let Some(common) = crate::git_files::common_dir(worktree) {
        return add_exclude_line(worktree, &common, line);
    }
    let mut git = Command::new("git");
    natamux_core::security::harden_git_at(&mut git, worktree);
    git.args(["rev-parse", "--git-common-dir"])
        .current_dir(worktree)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    natamux_core::login_path::apply(&mut git);
    let output = git.output()?;
    if !output.status.success() {
        return Ok(());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    add_exclude_line(worktree, Path::new(js_trim(&stdout)), line)
}

/// `common` is what `git rev-parse --git-common-dir` printed: absolute, or from the worktree.
fn add_exclude_line(worktree: &Path, common: &Path, line: &str) -> std::io::Result<()> {
    let info = if common.is_absolute() {
        common.join("info")
    } else {
        worktree.join(common).join("info")
    };
    let exclude = info.join("exclude");
    let text = if exclude.exists() {
        String::from_utf8_lossy(&fs::read(&exclude)?).into_owned()
    } else {
        String::new()
    };
    if text
        .split('\n')
        .any(|each| each.strip_suffix('\r').unwrap_or(each) == line)
    {
        return Ok(());
    }
    fs::create_dir_all(&info)?;
    let lead = if text.is_empty() || text.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    let mut file = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(&exclude)?;
    file.write_all(format!("{lead}{line}\n").as_bytes())
}

#[cfg(test)]
#[path = "hook_files_tests.rs"]
mod tests;
