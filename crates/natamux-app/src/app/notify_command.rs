//! The user's own command for a ring (Settings > General): it starts where the notifier works out
//! the rings, with one JSON object on stdin, and only observes: its output changes nothing in
//! Natamux. It is kept in `view.json`, never in a repository.

use std::io::{Read, Write};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use futures::channel::oneshot;
use natamux_core::login_path;
use serde_json::json;

use super::app_log;
use super::notify_rules::Ring;

const LIMIT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(20);
/// How long a failed command's last words are waited for: a child of its own may hold the pipe.
const LAST_WORDS: Duration = Duration::from_millis(500);
const LAST_WORDS_BYTES: usize = 300;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The saved command when it may run. Strict mode keeps task data on this machine, so the command
/// is off there, as the phone page is (`Dashboard::notify_command_off`).
pub fn active(command: &str, off: bool) -> Option<String> {
    let command = command.trim();
    (!off && !command.is_empty()).then(|| command.to_owned())
}

/// What the command reads. No title: that text leaves the machine only when the user's script
/// looks it up.
pub fn event_of(ring: &Ring) -> String {
    json!({
        "task": ring.task_id,
        "state": ring.state.name(),
        "stage": ring.stage,
        "reason": ring.reason(),
    })
    .to_string()
}

/// What the Test button sends.
pub fn test_event() -> String {
    json!({
        "task": "T-1",
        "state": "needs-input",
        "stage": "spec",
        "reason": "Test from Natamux Settings",
    })
    .to_string()
}

/// Runs the command once per event, in order, on a thread of its own. A failure goes to `app.log`;
/// the answer is how the last run ended.
pub fn start(command: String, events: Vec<String>) -> oneshot::Receiver<Result<(), String>> {
    let (done, answer) = oneshot::channel();
    let started = std::thread::Builder::new()
        .name("natamux-notify-command".into())
        .spawn(move || {
            let mut last = Ok(());
            for event in &events {
                last = run(&command, event, LIMIT);
                if let Err(reason) = &last {
                    app_log::write(&format!("notify command: {reason}"));
                }
            }
            let _ = done.send(last);
        });
    if let Err(error) = started {
        app_log::write(&format!("notify command: no thread: {error}"));
    }
    answer
}

fn run(command: &str, event: &str, limit: Duration) -> Result<(), String> {
    let mut child = shell(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("did not start: {error}"))?;
    let until = Instant::now() + limit;
    let last_words = child.stderr.take().map(last_line_of);
    if let Some(mut input) = child.stdin.take() {
        // A command that does not read its input may close the pipe first: that is no failure.
        let _ = writeln!(input, "{event}");
    }
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < until => std::thread::sleep(POLL),
            Ok(None) => {
                stop(&mut child);
                return Err(format!("stopped after {limit:?}"));
            }
            Err(error) => {
                stop(&mut child);
                return Err(error.to_string());
            }
        }
    };
    if status.success() {
        return Ok(());
    }
    let said = last_words
        .and_then(|words| words.recv_timeout(LAST_WORDS).ok())
        .unwrap_or_default();
    Err(if said.is_empty() {
        status.to_string()
    } else {
        format!("{status}: {said}")
    })
}

/// The command in the shell of the platform, in the home folder: the app's own folder may be a
/// repository in a dev run, and a relative path must not find a program there.
fn shell(command: &str) -> Command {
    #[cfg(windows)]
    let mut process = {
        use std::os::windows::process::CommandExt;
        let mut process = Command::new("cmd.exe");
        process
            .args(["/d", "/s", "/c"])
            .raw_arg(format!("\"{command}\""))
            .creation_flags(CREATE_NO_WINDOW);
        process
    };
    #[cfg(not(windows))]
    let mut process = {
        use std::os::unix::process::CommandExt;
        let mut process = Command::new("sh");
        // A group of its own, so the time limit also ends what the command started.
        process.args(["-c", command]).process_group(0);
        process
    };
    login_path::apply(&mut process);
    if let Some(home) = std::env::home_dir().filter(|home| home.is_dir()) {
        process.current_dir(home);
    }
    process
}

/// Ends the command and what it started.
fn stop(child: &mut Child) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
    }
    #[cfg(not(windows))]
    if let Ok(group) = i32::try_from(child.id()) {
        use nix::sys::signal::{Signal, killpg};
        let _ = killpg(nix::unistd::Pid::from_raw(group), Signal::SIGKILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// The last line of stderr, once the pipe closes. All of it is read, so a full pipe never blocks
/// the command.
fn last_line_of(mut pipe: ChildStderr) -> Receiver<String> {
    let (send, words) = mpsc::channel();
    std::thread::spawn(move || {
        let mut kept: Vec<u8> = Vec::new();
        let mut chunk = [0_u8; 4096];
        while let Ok(read) = pipe.read(&mut chunk) {
            if read == 0 {
                break;
            }
            kept.extend_from_slice(&chunk[..read]);
            kept.drain(..kept.len().saturating_sub(LAST_WORDS_BYTES));
        }
        let text = String::from_utf8_lossy(&kept);
        let last = text.lines().rev().map(str::trim).find(|l| !l.is_empty());
        let _ = send.send(last.unwrap_or_default().to_owned());
    });
    words
}

#[cfg(test)]
#[path = "notify_command_tests.rs"]
mod tests;
