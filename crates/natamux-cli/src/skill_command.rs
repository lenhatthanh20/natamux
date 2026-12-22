//! `natamux skill [topic]`: how Natamux works, for the agent that runs it. The pages are the files
//! of the Claude Code plugin, so every agent reads the same text, at the version of the app.

use crate::command::{Command, Line, UsageError, no_extra_arguments, usage};

#[derive(Debug, PartialEq, Eq)]
pub struct Topic {
    pub name: &'static str,
    markdown: &'static str,
}

macro_rules! page {
    ($path:literal) => {
        include_str!(concat!(
            "../../../plugins/natamux/skills/natamux-task/",
            $path
        ))
    };
}

/// What `natamux skill` prints without a topic. It names every topic.
static TASK: Topic = Topic {
    name: "task",
    markdown: page!("SKILL.md"),
};

pub static TOPICS: [Topic; 8] = [
    Topic {
        name: "subtasks",
        markdown: page!("references/subtasks.md"),
    },
    Topic {
        name: "stages",
        markdown: page!("references/stages.md"),
    },
    Topic {
        name: "config",
        markdown: page!("references/config.md"),
    },
    Topic {
        name: "app",
        markdown: page!("references/app.md"),
    },
    Topic {
        name: "github",
        markdown: page!("references/github.md"),
    },
    Topic {
        name: "phone",
        markdown: page!("references/phone.md"),
    },
    Topic {
        name: "security",
        markdown: page!("references/security.md"),
    },
    Topic {
        name: "troubleshooting",
        markdown: page!("references/troubleshooting.md"),
    },
];

impl Topic {
    /// The page without the front matter, which only skill loaders read. A Windows checkout puts
    /// CRs in the files.
    pub fn text(&self) -> String {
        let text = self.markdown.replace('\r', "");
        match text
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---\n"))
        {
            Some((_, body)) => body.trim_start().to_string(),
            None => text,
        }
    }
}

pub(crate) fn parse(line: &Line) -> Result<Command, UsageError> {
    no_extra_arguments(line.rest)?;
    let Some(name) = line.second else {
        return Ok(Command::Skill(&TASK));
    };
    match TOPICS.iter().find(|topic| topic.name == name) {
        Some(topic) => Ok(Command::Skill(topic)),
        None => usage(format!(
            "Unknown skill topic \"{name}\". Use one of: {}",
            TOPICS.each_ref().map(|topic| topic.name).join(", ")
        )),
    }
}
