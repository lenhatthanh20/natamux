//! The open shells of the daemon and what happens to them on their own: output, exit, quiet
//! moments, idle ends. `TerminalService` is the public side.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use natamux_proto::terminals::history::CATCH_UP_HISTORY_ROWS;
use natamux_proto::terminals::messages::ServerMessage;
use natamux_pty::{Env, PtyEvents};

use super::limits::{
    ENDED_IDLE_MS, MAX_SESSIONS, MAX_SESSIONS_PER_TASK, SHELL_PROGRAMS, WORKSPACE_QUIET_MS,
};
use super::screen_files::{read_screen, save_screen};
use super::service::TerminalOptions;
use super::service_phone::holds;
use super::session_input::set_size;
use super::session_lifecycle::{
    NewSession, close_session, parse_in_turns, session_key, shell_exited, spawn_session,
    table_at_exit, take_output,
};
use super::session_trim::start_unwatched;
use super::tickets::Tickets;
use super::types::{ClientRef, Session, SessionRef, Size, TerminalError, same_client};
use crate::agents::task_access::AgentTokens;
use crate::shared::event_bus::DaemonMessage;
use crate::shared::turns::Turns;

pub(super) struct Inner {
    pub(super) options: TerminalOptions,
    pub(super) env: Env,
    pub(super) sessions: Mutex<HashMap<String, SessionRef>>,
    pub(super) tickets: Mutex<Tickets>,
    /// The token each task's shells get as `NATAMUX_TOKEN`.
    pub(super) agent_tokens: Arc<AgentTokens>,
    /// By task: whether output came since the quiet timer was set.
    pub(super) output_seen: Mutex<HashMap<String, bool>>,
    pub(super) next_attach: AtomicU64,
    /// Held while a shell starts, so two attaches at once start one shell, and the limit holds.
    pub(super) starting: Mutex<()>,
    /// The size a client claimed last, for any shell. A shell that starts with nobody looking
    /// takes it, so its first viewer does not resize it (T-0403).
    pub(super) claimed_size: Mutex<Option<Size>>,
    /// The shells started since the daemon started: only the first start of a name shows the
    /// saved screen.
    pub(super) started: Mutex<HashSet<String>>,
    /// By shell: the output offset and the time of its last saved screen.
    pub(super) saved_screens: Mutex<HashMap<String, (u64, Instant)>>,
    /// Held while one shell's output is parsed: up to `parse_lanes` shells parse at once, so
    /// floods in many shells take at most 4 cores (on 1 or 2 cores, every core: see
    /// `parse_lanes`). Turns go in order, so a flood never keeps a quiet shell waiting more than
    /// a turn of each lane.
    pub(super) parsing: Turns,
    pub(super) this: Weak<Inner>,
}

/// How often a busy shell's screen is saved at most. The file is read only after a restart, so a
/// crash may lose this much; a quiet moment (WORKSPACE_QUIET_MS to twice that) saves at once.
const SCREEN_SAVE_EVERY: Duration = Duration::from_secs(30);

pub(super) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic in one shell (a bug) must not stop all the others.
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Ends the attach of one client.
pub struct Detach {
    pub(super) inner: Weak<Inner>,
    pub(super) session: Weak<Mutex<Session>>,
    pub(super) client: ClientRef,
    pub(super) attach: u64,
}

impl Detach {
    pub fn detach(&self) {
        let (Some(inner), Some(session)) = (self.inner.upgrade(), self.session.upgrade()) else {
            return;
        };
        let mut guard = lock(&session);
        let Some(index) = guard.clients.iter().position(|(client, state)| {
            same_client(client, &self.client) && state.attach == self.attach
        }) else {
            return;
        };
        guard.clients.remove(index);
        if let Some(job) = guard.snapshot.as_mut() {
            job.clients
                .retain(|client| !same_client(client, &self.client));
        }
        // The client that claimed the size last decides it again.
        let last = guard
            .clients
            .iter()
            .rev()
            .find(|(_, state)| state.claimed)
            .map(|(_, state)| state.size);
        if let Some(size) = last {
            // During a phone hold the size waits: the hold's end picks the claimed size again.
            if !holds(&guard) {
                set_size(&mut guard, size);
            }
        } else if guard.clients.is_empty() {
            start_unwatched(&mut guard);
            inner.close_when_idle(&mut guard);
        }
    }
}

impl Inner {
    pub(super) fn now(&self) -> u64 {
        self.options.scheduler.now()
    }

    /// A client on screen took a shell's size.
    pub(super) fn claimed(&self, size: Size) {
        *lock(&self.claimed_size) = Some(size);
    }

    pub(super) fn get(&self, task_id: &str, terminal: &str) -> Option<SessionRef> {
        lock(&self.sessions)
            .get(&session_key(task_id, terminal))
            .cloned()
    }

    pub(super) fn is_current(&self, key: &str, session: &SessionRef) -> bool {
        lock(&self.sessions)
            .get(key)
            .is_some_and(|known| Arc::ptr_eq(known, session))
    }

    /// Saves the screen of each shell of the task that printed since its last save. A busy shell
    /// is saved at most once in SCREEN_SAVE_EVERY, so a crash loses at most that much; `now`
    /// skips that wait, for a quiet moment and the shutdown.
    pub(super) fn save_screens(&self, task_id: &str, now: bool) {
        let Some(data_dir) = &self.options.screens_in else {
            return;
        };
        for session in self.sessions_of_task(task_id) {
            let (key, terminal, offset, exited) = {
                let guard = lock(&session);
                let key = session_key(&guard.task_id, &guard.terminal);
                (key, guard.terminal.clone(), guard.offset, guard.exited)
            };
            if exited || !self.due_screen(&key, offset, now) {
                continue;
            }
            let screen = lock(&session).screen.snapshot_tail(CATCH_UP_HISTORY_ROWS);
            // The screen is a convenience: a full disk must not break a shell.
            let _ = save_screen(data_dir, task_id, &terminal, &screen);
        }
    }

    /// Whether a shell's screen is due a save, and if so, marks it saved.
    fn due_screen(&self, key: &str, offset: u64, now: bool) -> bool {
        let mut saved = lock(&self.saved_screens);
        let at = Instant::now();
        if let Some((saved_offset, saved_at)) = saved.get(key)
            && (*saved_offset == offset
                || (!now && at.duration_since(*saved_at) < SCREEN_SAVE_EVERY))
        {
            return false;
        }
        saved.insert(key.to_string(), (offset, at));
        true
    }

    pub(super) fn save_all_screens(&self) {
        let all: Vec<SessionRef> = lock(&self.sessions).values().cloned().collect();
        let tasks: HashSet<String> = all
            .iter()
            .map(|session| lock(session).task_id.clone())
            .collect();
        for task_id in tasks {
            self.save_screens(&task_id, true);
        }
    }

    /// The shells of one task, found by key: no other session is locked, so a parser that holds
    /// one of another task never makes this wait. Task ids never hold the `/` of the key.
    pub(super) fn sessions_of_task(&self, task_id: &str) -> Vec<SessionRef> {
        let prefix = session_key(task_id, "");
        lock(&self.sessions)
            .iter()
            .filter(|(key, _)| key.starts_with(&prefix))
            .map(|(_, session)| Arc::clone(session))
            .collect()
    }

    pub(super) fn sessions_where(&self, wanted: impl Fn(&Session) -> bool) -> Vec<SessionRef> {
        let all: Vec<SessionRef> = lock(&self.sessions).values().cloned().collect();
        all.into_iter()
            .filter(|session| wanted(&lock(session)))
            .collect()
    }

    pub(super) fn publish_shells_changed(&self, task_id: &str) {
        if let Some(bus) = &self.options.bus {
            bus.publish(DaemonMessage::ShellsChanged {
                task_id: task_id.into(),
            });
        }
    }

    pub(super) fn with_client(
        &self,
        task_id: &str,
        terminal: &str,
        client: &ClientRef,
        run: impl FnOnce(&mut Session),
    ) {
        if let Some(session) = self.get(task_id, terminal) {
            let mut guard = lock(&session);
            if guard
                .clients
                .iter()
                .any(|(known, _)| same_client(known, client))
            {
                run(&mut guard);
            }
        }
    }

    /// The shell, and whether this call started it. The check and the start are one step: two
    /// clients that open a terminal that does not run yet get the same shell.
    pub(super) fn ensure(
        &self,
        task_id: &str,
        terminal: &str,
        size: Size,
    ) -> Result<(SessionRef, bool), TerminalError> {
        if let Some(session) = self.get(task_id, terminal) {
            return Ok((session, false));
        }
        let _starting = lock(&self.starting);
        match self.get(task_id, terminal) {
            Some(session) => Ok((session, false)),
            None => self
                .start(task_id, terminal, size)
                .map(|session| (session, true)),
        }
    }

    pub(super) fn start(
        &self,
        task_id: &str,
        terminal: &str,
        size: Size,
    ) -> Result<SessionRef, TerminalError> {
        let cwd = (self.options.workspace_of)(task_id)?;
        {
            let sessions = lock(&self.sessions);
            if sessions.len() >= MAX_SESSIONS {
                return Err(TerminalError::Limit(MAX_SESSIONS));
            }
            let prefix = session_key(task_id, "");
            let own = sessions.keys().filter(|key| key.starts_with(&prefix));
            if own.count() >= MAX_SESSIONS_PER_TASK {
                return Err(TerminalError::Limit(MAX_SESSIONS_PER_TASK));
            }
        }
        let key = session_key(task_id, terminal);
        let first = !lock(&self.started).contains(&key);
        let restored = match &self.options.screens_in {
            Some(data_dir) if first => read_screen(data_dir, task_id, terminal),
            _ => None,
        };
        let session = spawn_session(NewSession {
            spawn: self.options.spawn.as_ref(),
            env: &self.env,
            agent_token: self.agent_tokens.token_for(task_id),
            cwd: &cwd,
            task_id,
            terminal,
            size,
            scheduler: &self.options.scheduler,
            trace_input: self.options.trace_input,
            restored,
        })?;
        lock(&self.sessions).insert(key.clone(), Arc::clone(&session));
        lock(&self.started).insert(key.clone());
        self.publish_shells_changed(task_id);
        let events = self.events(key, &session);
        {
            let mut guard = lock(&session);
            start_unwatched(&mut guard);
            guard.pty.start(events);
        }
        Ok(session)
    }

    pub(super) fn events(&self, key: String, session: &SessionRef) -> PtyEvents {
        let (inner, weak) = (self.this.clone(), Arc::downgrade(session));
        let (exit_inner, exit_weak, exit_key) = (inner.clone(), weak.clone(), key.clone());
        PtyEvents {
            on_data: Box::new(move |read| {
                let (Some(inner), Some(session)) = (inner.upgrade(), weak.upgrade()) else {
                    return;
                };
                // A closed shell may still print while it ends. Nobody looks at it any more.
                if !inner.is_current(&key, &session) {
                    return;
                }
                let parse = |guard: &mut Session, piece| {
                    let data = take_output(guard, piece);
                    (data, guard.task_id.clone(), guard.terminal.clone())
                };
                parse_in_turns(
                    &inner.parsing,
                    &read,
                    &*session,
                    parse,
                    |(data, task_id, terminal)| {
                        if !data.is_empty() {
                            inner.output(&task_id, &terminal, &data);
                        }
                    },
                );
            }),
            on_exit: Box::new(move |code| {
                let (Some(inner), Some(session)) = (exit_inner.upgrade(), exit_weak.upgrade())
                else {
                    return;
                };
                let table = table_at_exit(&session);
                let (task_id, terminal) = {
                    let mut guard = lock(&session);
                    shell_exited(&mut guard, code, table.as_deref());
                    (guard.task_id.clone(), guard.terminal.clone())
                };
                let (removed, replaced) = {
                    let mut sessions = lock(&inner.sessions);
                    let known = sessions.get(&exit_key);
                    let current = known.is_some_and(|known| Arc::ptr_eq(known, &session));
                    let replaced = known.is_some() && !current;
                    (current && sessions.remove(&exit_key).is_some(), replaced)
                };
                if removed {
                    inner.publish_shells_changed(&task_id);
                }
                // Also for a shell that `close_one` forgot already: its agent ended all the same.
                // Not when a new shell took the name meanwhile: the listener knows a shell by
                // its name, and would clear what the new agent has.
                if let (false, Some(listener)) = (replaced, &inner.options.on_exit) {
                    listener(&task_id, &terminal);
                }
            }),
        }
    }

    pub(super) fn output(&self, task_id: &str, terminal: &str, data: &[u8]) {
        if self.options.on_output_idle.is_some() || self.options.screens_in.is_some() {
            self.note_output(task_id);
        }
        if let Some(listener) = &self.options.on_output {
            listener(task_id, terminal, data);
        }
    }

    /// A flag per task, not a new timer per chunk, so a flood stays cheap. The quiet moment is
    /// between WORKSPACE_QUIET_MS and twice that.
    pub(super) fn note_output(&self, task_id: &str) {
        let mut seen = lock(&self.output_seen);
        if let Some(flag) = seen.get_mut(task_id) {
            *flag = true;
            return;
        }
        seen.insert(task_id.to_string(), false);
        drop(seen);
        self.check_quiet(task_id.to_string());
    }

    pub(super) fn check_quiet(&self, task_id: String) {
        let inner = self.this.clone();
        self.options.scheduler.after(WORKSPACE_QUIET_MS, move || {
            let Some(inner) = inner.upgrade() else {
                return;
            };
            let busy = {
                let mut seen = lock(&inner.output_seen);
                let busy = seen.get(&task_id) == Some(&true);
                if busy {
                    seen.insert(task_id.clone(), false);
                } else {
                    seen.remove(&task_id);
                }
                busy
            };
            // Screen files and session locks: off the timer thread, so no flush of another
            // shell waits for them.
            let scheduler = Arc::clone(&inner.options.scheduler);
            scheduler.off_thread(move || inner.quiet_checked(task_id, busy));
        });
    }

    /// The work of a quiet check. `busy`: output came since the last check.
    fn quiet_checked(&self, task_id: String, busy: bool) {
        if busy {
            self.save_screens(&task_id, false);
            self.note_foreground(&task_id);
            self.check_quiet(task_id);
            return;
        }
        self.save_screens(&task_id, true);
        if let Some(listener) = &self.options.on_output_idle {
            listener(&task_id);
        }
        self.note_foreground(&task_id);
    }

    /// A program that starts or ends in a shell prints something. The dashboards show it: tell
    /// them when it changed. Checked on each tick while output goes on too, as an agent's
    /// spinner keeps the output from going quiet for its whole turn.
    pub(super) fn note_foreground(&self, task_id: &str) {
        let mut changed = Vec::new();
        for session in self.sessions_of_task(task_id) {
            let mut guard = lock(&session);
            let program = guard.pty.foreground();
            if program != guard.program {
                changed.push(guard.terminal.clone());
            }
            guard.program = program;
        }
        if changed.is_empty() {
            return;
        }
        changed.sort();
        if let Some(bus) = &self.options.bus {
            bus.publish(DaemonMessage::ProgramsChanged {
                task_id: task_id.into(),
                terminals: changed,
            });
        }
    }

    /// Forgets the shell at once, then ends it; its clients get `farewell`. False when it was not
    /// open.
    pub(super) fn close_one(&self, task_id: &str, terminal: &str, farewell: ServerMessage) -> bool {
        let Some(session) = lock(&self.sessions).remove(&session_key(task_id, terminal)) else {
            return false;
        };
        self.publish_shells_changed(task_id);
        let strong = Arc::clone(&session);
        close_session(&mut lock(&session), strong, farewell);
        true
    }

    /// An ended task needs no shell that nobody looks at. One that runs a program, such as a dev
    /// server, is checked again later.
    pub(super) fn close_when_idle(&self, session: &mut Session) {
        let ended = self
            .options
            .is_ended
            .as_ref()
            .is_some_and(|is_ended| is_ended(&session.task_id));
        if !ended {
            return;
        }
        let scheduler = Arc::clone(&session.scheduler);
        scheduler.clear(&mut session.idle_timer);
        let (inner, weak) = (self.this.clone(), session.this.clone());
        session.idle_timer = Some(scheduler.after(ENDED_IDLE_MS, move || {
            let (Some(inner), Some(session)) = (inner.upgrade(), weak.upgrade()) else {
                return;
            };
            let key = {
                let guard = lock(&session);
                session_key(&guard.task_id, &guard.terminal)
            };
            if !inner.is_current(&key, &session) {
                return;
            }
            let mut guard = lock(&session);
            guard.idle_timer = None;
            if !guard.clients.is_empty() {
                return;
            }
            let program = guard.pty.foreground();
            let busy = program.as_deref().is_some_and(|program| {
                let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
                !SHELL_PROGRAMS.contains(&name)
            });
            if busy {
                inner.close_when_idle(&mut guard);
                return;
            }
            let (task_id, terminal) = (guard.task_id.clone(), guard.terminal.clone());
            drop(guard);
            inner.close_one(&task_id, &terminal, ServerMessage::Exit { code: None });
        }));
    }
}
