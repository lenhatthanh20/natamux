//! The turns of Codex that have not ended, and for how long each sent no hook (see `silent_turns`).
//! Kept in memory only: after a restart of the daemon a turn counts from its next hook.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use natamux_agents::hooks::{NormalizedHook, Signal};

pub(super) const CODEX: &str = "codex";

/// The checks in a row without a hook before the session file is read.
// shortcut: one read for each silence, so a turn that fails later shows only as quiet; read again
// when the file grew, if real turns do that. A limit refuses the call right after a hook.
const SILENT_CHECKS: u32 = 3;

struct OpenTurn {
    file: String,
    /// The checks since its last hook.
    checks: u32,
}

pub(super) struct SilentTurn {
    pub(super) task_id: String,
    pub(super) terminal: String,
    pub(super) file: String,
}

/// The turns of Codex that have not ended, by task and terminal.
#[derive(Default)]
pub(super) struct OpenTurns(Mutex<HashMap<(String, String), OpenTurn>>);

impl OpenTurns {
    fn lock(&self) -> MutexGuard<'_, HashMap<(String, String), OpenTurn>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Each hook starts the count again. A turn end, or another agent in the shell, ends it.
    pub(super) fn note(&self, task_id: &str, terminal: &str, agent: &str, hook: &NormalizedHook) {
        let ended = hook.signal.ends_turn() || hook.signal == Signal::Failed;
        let key = (task_id.to_string(), terminal.to_string());
        let mut turns = self.lock();
        match &hook.transcript {
            Some(file) if agent == CODEX && !ended => {
                let file = file.clone();
                turns.insert(key, OpenTurn { file, checks: 0 });
            }
            _ => {
                turns.remove(&key);
            }
        }
    }

    pub(super) fn is_open(&self, task_id: &str, terminal: &str) -> bool {
        let key = (task_id.to_string(), terminal.to_string());
        self.lock().contains_key(&key)
    }

    pub(super) fn forget(&self, task_id: &str, terminal: &str) {
        let key = (task_id.to_string(), terminal.to_string());
        self.lock().remove(&key);
    }

    /// Counts one more check, and gives the turns that are silent long enough at this one.
    pub(super) fn check(&self) -> Vec<SilentTurn> {
        let mut silent = Vec::new();
        for ((task_id, terminal), turn) in self.lock().iter_mut() {
            turn.checks = turn.checks.saturating_add(1);
            if turn.checks == SILENT_CHECKS {
                silent.push(SilentTurn {
                    task_id: task_id.clone(),
                    terminal: terminal.clone(),
                    file: turn.file.clone(),
                });
            }
        }
        silent
    }

    /// Ends the turn. False when a hook came since the check: the agent works again.
    pub(super) fn take(&self, turn: &SilentTurn) -> bool {
        let key = (turn.task_id.clone(), turn.terminal.clone());
        let mut turns = self.lock();
        let open = turns.get(&key);
        let silent = open.is_some_and(|open| open.checks >= SILENT_CHECKS);
        if silent {
            turns.remove(&key);
        }
        silent
    }
}
