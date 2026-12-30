//! Which agents get their hook file in a new terminal: the ones that are installed.

use std::collections::HashMap;

use natamux_proto::agents::custom::CustomAgent;
use natamux_proto::agents::start::HOOK_AGENTS;

use crate::launch::{default_program, other_programs};

/// The agents with a program that `found` finds: the default one or its other name, the one in
/// `configured` (`NATAMUX_<AGENT>_COMMAND`), or that of a custom agent on this base.
/// shortcut: another agent that is only an alias of the user's shell gets no file; asking the
/// shell instead would start a login shell for each terminal.
pub fn agents_to_hook(
    configured: &HashMap<String, String>,
    customs: &[CustomAgent],
    found: impl Fn(&str) -> bool,
) -> Vec<&'static str> {
    let installed = |agent: &str| {
        let own = configured.get(agent).map(String::as_str);
        let mut custom = customs.iter().filter(|each| each.base == agent);
        found(default_program(agent))
            || other_programs(agent).iter().any(|program| found(program))
            || own.is_some_and(&found)
            || custom.any(|each| found(&each.command))
    };
    HOOK_AGENTS
        .into_iter()
        // Claude Code is often a shell alias, which a PATH lookup does not find.
        .filter(|agent| *agent == "claude-code" || installed(agent))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(
        configured: &[(&str, &str)],
        customs: &[(&str, &str)],
        installed: &[&str],
    ) -> Vec<&'static str> {
        let configured = configured
            .iter()
            .map(|(agent, program)| (agent.to_string(), program.to_string()))
            .collect();
        let customs: Vec<CustomAgent> = customs
            .iter()
            .map(|(base, command)| CustomAgent {
                id: format!("my-{base}"),
                base: base.to_string(),
                command: command.to_string(),
            })
            .collect();
        agents_to_hook(&configured, &customs, |name| installed.contains(&name))
    }

    #[test]
    fn only_claude_code_is_chosen_with_no_agent_installed() {
        assert_eq!(chosen(&[], &[], &[]), ["claude-code"]);
    }

    #[test]
    fn an_agent_is_chosen_by_its_program_or_its_other_name() {
        assert_eq!(chosen(&[], &[], &["codex"]), ["claude-code", "codex"]);
        for name in ["cursor-agent", "agent"] {
            assert_eq!(chosen(&[], &[], &[name]), ["claude-code", "cursor"]);
        }
        // Followed by its terminal only: it has no hook file.
        assert_eq!(chosen(&[], &[], &["aider"]), ["claude-code"]);
    }

    #[test]
    fn a_configured_program_counts_only_when_it_is_found() {
        let configured = [("gemini", "/opt/my-gemini")];
        assert_eq!(
            chosen(&configured, &[], &["/opt/my-gemini"]),
            ["claude-code", "gemini"]
        );
        assert_eq!(chosen(&configured, &[], &[]), ["claude-code"]);
    }

    #[test]
    fn a_custom_agent_counts_for_its_base_only_when_its_command_is_found() {
        let customs = [("qwen", "my-qwen --fast"), ("other", "my-tool")];
        assert_eq!(
            chosen(&[], &customs, &["my-qwen --fast", "my-tool"]),
            ["claude-code", "qwen"]
        );
        assert_eq!(chosen(&[], &customs, &["my-tool"]), ["claude-code"]);
    }
}
