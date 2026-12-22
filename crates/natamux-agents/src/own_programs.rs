//! `agents.programs` of a project: names of the user's own programs that run a known agent.

use std::collections::BTreeMap;

use natamux_core::js::js_trim;

use crate::launch::{program_name, program_of_line};

/// The agent of a command line that runs one of `programs`.
pub fn agent_of_own_program<'a>(
    line: &str,
    programs: &'a BTreeMap<String, String>,
) -> Option<&'a str> {
    let name = program_of_line(line);
    let mut programs = programs.iter();
    let own = programs.find(|(program, _)| program_name(js_trim(program)) == name);
    own.map(|(_, agent)| agent.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_an_agent_by_a_program_name_of_the_project() {
        let own = ("my-claude".to_string(), "claude-code".to_string());
        let programs = BTreeMap::from([own]);
        for line in ["/opt/my-claude -v", "node my-claude.js", "my-claude.exe"] {
            assert_eq!(agent_of_own_program(line, &programs), Some("claude-code"));
        }
        for line in ["vim my-claude", "my-claude-2", ""] {
            assert_eq!(agent_of_own_program(line, &programs), None, "{line}");
        }
    }
}
