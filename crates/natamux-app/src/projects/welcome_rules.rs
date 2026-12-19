//! Words and small rules of the welcome screen, kept out of the view so tests can reach them.

use natamux_proto::projects::repo::Repo;

/// The agents step 2 shows as chips: the `AGENT_CHOICES` ids of the agents with hooks, in that
/// order. The docs list how to sign in to each one.
pub const WELCOME_AGENTS: [&str; 8] = [
    "claude-code",
    "codex",
    "gemini",
    "copilot",
    "cursor",
    "opencode",
    "qwen",
    "droid",
];

pub const SUBTITLE: &str = "Run coding agents side by side. Three steps to start.";

pub const SIGN_IN_BODY: &str = "Natamux runs your agents in its terminals. Open any terminal, start the agent you use and sign in once, as it asks. Supported agents:";

pub const AGENTS_DOCS_LINK: &str = "How to sign in to each agent";

pub const AGENTS_DOCS_URL: &str = "https://natamux.dev/docs/agents/";

pub const NO_PROJECT_TIP: &str = "Add a project first";

/// Step 1 body once a project exists; `None` with no project.
pub fn project_line(repos: &[Repo]) -> Option<String> {
    let first = repos.first()?;
    Some(match repos.len() - 1 {
        0 => format!("{} is ready.", first.name),
        more => format!("{} and {more} more are ready.", first.name),
    })
}

/// The project "Open workflow settings" opens.
pub fn settings_target(repos: &[Repo]) -> Option<&str> {
    repos.first().map(|repo| repo.id.as_str())
}

pub fn added_text(name: &str) -> String {
    format!("Added {name}.")
}

#[cfg(test)]
#[path = "welcome_rules_tests.rs"]
mod tests;
