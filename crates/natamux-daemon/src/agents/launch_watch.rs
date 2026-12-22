//! The watch of an agent that just started: the last text of its terminal, read for a shell that
//! cannot find the agent, a sign-in screen, or the mark of an agent that ended with an error.
//! Once the agent had time to come up, only that mark is looked for, in the bytes, until the agent
//! ends or its shell closes.
//!
//! A watch is taken out of the map while a chunk is read, so the text work holds no lock that
//! the output of the other terminals waits for.

use std::collections::HashMap;

use natamux_agents::custom::agent_kind;
use natamux_agents::sign_in::sign_in_line;

use super::Job;
use crate::agents::launch_text::{
    failed_code, failed_mark_at, last_line, last_output, not_found_in, quoted, tail,
    without_escapes,
};
use crate::agents::runner::AgentLaunch;

/// The last bit of text kept to join a line that came in two pieces, in UTF-16 units.
const WATCH_TEXT_UNITS: usize = 4000;
/// Longer than the failed mark with any exit code, in bytes.
const MARK_BYTES: usize = 64;
/// Enough bytes for the last lines of a terminal, with their colors.
const RECENT_BYTES: usize = 4096;
const ESC: u8 = 0x1b;

pub(super) struct LaunchWatch {
    launch: AgentLaunch,
    pub(super) at: i64,
    text: String,
    /// Windows types the whole launch line, prompt and all, and the terminal echoes it. Its first
    /// line is left out once, so a prompt that names a sign-in line does not match.
    echo_left: bool,
    /// The last bytes of the terminal, for the cause of a failure. Only copied here: nothing is
    /// read in them until the failed mark comes.
    recent: Vec<u8>,
}

impl LaunchWatch {
    pub(super) fn new(launch: AgentLaunch, at: i64, echo_left: bool) -> LaunchWatch {
        LaunchWatch {
            launch,
            at,
            text: String::new(),
            echo_left,
            recent: Vec::new(),
        }
    }

    fn keep_recent(&mut self, data: &[u8]) {
        let from = data.len().saturating_sub(RECENT_BYTES);
        self.recent.extend_from_slice(&data[from..]);
        // Twice the length, so most chunks move nothing.
        if self.recent.len() > 2 * RECENT_BYTES {
            let old = self.recent.len() - RECENT_BYTES;
            self.recent.drain(..old);
        }
    }

    /// The last lines before the failed mark.
    fn output(&self) -> Option<String> {
        let text = String::from_utf8_lossy(&self.recent);
        last_output(&text[..failed_mark_at(&text)?])
    }

    /// Reads a chunk of the terminal. None: nothing was seen, the watch goes on. Else the watch
    /// ends, with the job for what was seen, if it needs one.
    pub(super) fn read(&mut self, data: &[u8]) -> Option<Option<Job>> {
        // A line can come in two pieces; the last bit of text is enough to join them. Decoded
        // only here, while a launch is watched: the rest needs no text.
        let decoded = String::from_utf8_lossy(data);
        let mut chunk: &str = &decoded;
        if self.echo_left {
            match chunk.split_once('\n') {
                Some((_, rest)) => {
                    self.echo_left = false;
                    chunk = rest;
                }
                None => chunk = "",
            }
        }
        self.keep_recent(chunk.as_bytes());
        let mut text = std::mem::take(&mut self.text);
        text.push_str(chunk);
        self.text = tail(text, WATCH_TEXT_UNITS);
        let launch = &self.launch;
        let task_id = || launch.task_id.clone();
        let plain = without_escapes(&self.text);
        if let Some(line) = not_found_in(&plain, &launch.program) {
            return Some(Some(Job::Failed {
                task_id: task_id(),
                launch: launch.clone(),
                at: self.at,
                line,
            }));
        }
        // Sign-in before the failed mark: the same output gives the same state, however the
        // terminal splits it into chunks.
        let kind = agent_kind(&launch.agent);
        if let Some(line) = sign_in_line(&kind, &plain) {
            return Some(Some(Job::SignIn {
                task_id: task_id(),
                launch: launch.clone(),
                line: quoted(&line),
            }));
        }
        let mark = failed_mark_at(&self.text)?;
        let code = failed_code(&self.text, mark)?;
        let line = last_line(&self.text[..mark]);
        Some(Some(Job::Ended {
            task_id: task_id(),
            launch: launch.clone(),
            at: self.at,
            line,
            code,
            output: self.output(),
        }))
    }

    /// As `read`, for an agent that had time to come up: only its failed mark counts now. This
    /// runs for every chunk until the shell closes, so of a chunk with no title in it only the
    /// last bytes are copied.
    pub(super) fn read_end(&mut self, data: &[u8]) -> Option<Option<Job>> {
        self.keep_recent(data);
        // Of the text kept so far, only the start of a mark counts.
        let kept = std::mem::take(&mut self.text);
        let mut text = mark_start(&kept).to_string();
        let from = if text.is_empty() { title_at(data)? } else { 0 };
        text.push_str(&String::from_utf8_lossy(&data[from..]));
        let mark = failed_mark_at(&text);
        if let Some(code) = mark.and_then(|mark| failed_code(&text, mark)) {
            return Some(code.map(|code| Job::Exited {
                task_id: self.launch.task_id.clone(),
                launch: self.launch.clone(),
                code,
                output: self.output(),
            }));
        }
        // A mark can come in two pieces: its start is kept, and no other text.
        self.text = mark_start(&text).to_string();
        None
    }
}

/// Where the first title (`ESC ]`) starts in a chunk, or an ESC at its end that may start one.
fn title_at(data: &[u8]) -> Option<usize> {
    let title = data.windows(2).position(|pair| pair == [ESC, b']']);
    title.or_else(|| (data.last() == Some(&ESC)).then(|| data.len() - 1))
}

/// The end of the text where a mark may have started: its last title, when that is short.
fn mark_start(text: &str) -> &str {
    let title = text.rfind("\x1b]");
    let at = title.or_else(|| text.ends_with('\x1b').then(|| text.len() - 1));
    match at {
        Some(at) if text.len() - at < MARK_BYTES => &text[at..],
        _ => "",
    }
}

/// The watches by task, then terminal: a chunk finds its own with no new key, and this runs for
/// every chunk of every terminal while any launch is watched.
#[derive(Default)]
pub(super) struct Launches(HashMap<String, HashMap<String, LaunchWatch>>);

impl Launches {
    /// Watches a start. An older watch of the terminal ends.
    pub(super) fn insert(&mut self, watch: LaunchWatch) {
        let (task_id, terminal) = (&watch.launch.task_id, &watch.launch.terminal);
        let terminals = self.0.entry(task_id.clone()).or_default();
        terminals.insert(terminal.clone(), watch);
    }

    /// Takes the watch of a terminal out, to read a chunk. The chunks of one terminal come one
    /// after the other, so none misses the watch meanwhile.
    pub(super) fn take(&mut self, task_id: &str, terminal: &str) -> Option<LaunchWatch> {
        let terminals = self.0.get_mut(task_id)?;
        let watch = terminals.remove(terminal)?;
        if terminals.is_empty() {
            self.0.remove(task_id);
        }
        Some(watch)
    }

    /// The shell of a terminal closed: its agent is gone, and so is the watch.
    pub(super) fn drop_watch(&mut self, task_id: &str, terminal: &str) {
        self.take(task_id, terminal);
    }

    /// Puts a watch back after a chunk. An agent started in the terminal meanwhile has a watch
    /// of its own, which stays: it would have replaced this one.
    pub(super) fn put_back(&mut self, watch: LaunchWatch) {
        let (task_id, terminal) = (&watch.launch.task_id, &watch.launch.terminal);
        let terminals = self.0.entry(task_id.clone()).or_default();
        terminals.entry(terminal.clone()).or_insert(watch);
    }
}

#[cfg(test)]
#[path = "launch_watch_tests.rs"]
mod tests;
