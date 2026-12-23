//! Whether the installed Claude Code knows the `Interrupt` hook. Up to 2.1.331 it opens a dialog at
//! start when a settings file names an event it does not know, and that would hold a launch.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::{Duration, SystemTime};

use natamux_core::login_path;
use natamux_proto::agents::custom::CustomAgent;

use crate::custom::custom_agents;

/// The first version with the hook (changelog of Claude Code).
const INTERRUPT_SINCE: [u32; 3] = [2, 1, 335];
/// It answers in about 0.1 s; the first run after an update can take longer.
const ANSWER_WITHIN: Duration = Duration::from_secs(3);

/// The size and the time of a program's file: an update changes them.
type Stamp = (u64, Option<SystemTime>);

/// What each program answered, so it runs once for each update.
static ANSWERS: Mutex<BTreeMap<PathBuf, (Stamp, bool)>> = Mutex::new(BTreeMap::new());

/// Whether the Claude Code of a command line knows the `Interrupt` hook. False when that cannot be
/// told: no such program, no answer, or a program with another name, which is never run for this.
pub fn knows_interrupt(program: &str) -> bool {
    let Some(file) = login_path::program_file(program) else {
        return false;
    };
    let is_claude = file
        .file_stem()
        .is_some_and(|name| name.eq_ignore_ascii_case("claude"));
    let Some(meta) = std::fs::metadata(&file).ok().filter(|_| is_claude) else {
        return false;
    };
    let stamp = (meta.len(), meta.modified().ok());
    let mut answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((asked, knows)) = answers.get(&file)
        && *asked == stamp
    {
        return *knows;
    }
    let mut command = Command::new(&file);
    // Not in the folder of the daemon or of a repository: a config there must not count.
    command.arg("--version").current_dir(std::env::temp_dir());
    login_path::apply(&mut command);
    // No answer is not kept, so a slow first run is asked again.
    let Some(version) = version_of(&mut command, ANSWER_WITHIN) else {
        return false;
    };
    let knows = version >= INTERRUPT_SINCE;
    answers.insert(file, (stamp, knows));
    knows
}

/// Whether every Claude Code that Natamux may start knows the hook, as `knows` tells. They all read
/// the one hook file of a worktree. `configured`: the program of `NATAMUX_CLAUDE_COMMAND`, if set.
pub fn all_know_interrupt(configured: Option<&str>, knows: impl Fn(&str) -> bool) -> bool {
    claude_programs(configured, &custom_agents())
        .iter()
        .all(|program| knows(program))
}

/// The `claude` of a shell, the configured program and those of the custom agents.
fn claude_programs(configured: Option<&str>, customs: &[CustomAgent]) -> Vec<String> {
    let customs = customs
        .iter()
        .filter(|agent| agent.base == "claude-code")
        .map(|agent| agent.command.as_str());
    ["claude"]
        .into_iter()
        .chain(configured.filter(|program| !program.trim().is_empty()))
        .chain(customs)
        .map(String::from)
        .collect()
}

/// The version in the first line that a command prints.
fn version_of(command: &mut Command, within: Duration) -> Option<[u32; 3]> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let (told, first_line) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut line = String::new();
            let _ = BufReader::new(out.take(200)).read_line(&mut line);
            let _ = told.send(line);
        });
    }
    let line = first_line.recv_timeout(within).ok();
    let _ = child.kill();
    let _ = child.wait();
    version_in(&line?)
}

/// `2.1.356 (Claude Code)`. Another program of that name prints something else.
fn version_in(line: &str) -> Option<[u32; 3]> {
    let version = line.trim().strip_suffix(" (Claude Code)")?;
    let mut parts = version.split('.').map(|part| part.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_version_of_claude_code_only() {
        assert_eq!(version_in("2.1.356 (Claude Code)\n"), Some([2, 1, 356]));
        for other in ["", "v24.1.0", "2.1 (Claude Code)", "x (Claude Code)"] {
            assert_eq!(version_in(other), None, "{other}");
        }
    }

    #[test]
    fn compares_versions_by_number() {
        for (line, knows) in [
            ("2.1.334 (Claude Code)", false),
            ("2.1.335 (Claude Code)", true),
            ("2.1.99 (Claude Code)", false),
            ("2.2.0 (Claude Code)", true),
            ("1.9.999 (Claude Code)", false),
        ] {
            let version = version_in(line).unwrap();
            assert_eq!(version >= INTERRUPT_SINCE, knows, "{line}");
        }
    }

    #[test]
    fn a_program_that_is_not_there_or_not_claude_counts_as_old() {
        assert!(!knows_interrupt("natamux-no-such-program"));
        assert!(!knows_interrupt("/no/such/folder/claude"));
        assert!(!knows_interrupt(""));
        assert!(!knows_interrupt("git"));
    }

    #[test]
    fn every_program_that_may_run_claude_code_counts() {
        let custom = |base: &str, command: &str| CustomAgent {
            id: command.into(),
            base: base.into(),
            command: command.into(),
        };
        let customs = [
            custom("claude-code", "/opt/pinned/claude"),
            custom("codex", "my-codex"),
        ];
        assert_eq!(
            claude_programs(Some("/opt/tools/claude"), &customs),
            ["claude", "/opt/tools/claude", "/opt/pinned/claude"]
        );
        for unset in [None, Some(" ")] {
            assert_eq!(claude_programs(unset, &[]), ["claude"]);
        }
    }

    #[cfg(unix)]
    fn sh(script: &str, within: Duration) -> Option<[u32; 3]> {
        version_of(Command::new("sh").args(["-c", script]), within)
    }

    #[cfg(unix)]
    #[test]
    fn asks_the_program_and_does_not_wait_for_ever() {
        let answer = "echo '2.1.335 (Claude Code)'; exec sleep 60";
        assert_eq!(sh(answer, Duration::from_secs(30)), Some([2, 1, 335]));
        assert_eq!(sh("exec sleep 60", Duration::from_millis(50)), None);
        assert_eq!(sh("exit 1", Duration::from_secs(30)), None);
    }
}
