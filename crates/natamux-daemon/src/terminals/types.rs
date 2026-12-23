//! The state of a shell and of each client that shows it (`terminal-types.ts`).

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, Weak};

use hyper::body::Bytes;
use natamux_proto::terminals::messages::ServerMessage;
use natamux_pty::input_gap::InputKind;
use natamux_pty::{Pty, TableReader};
use natamux_screen::Screen;

use crate::shared::scheduler::{Scheduler, TimerId};

/// A binary frame (output bytes for xterm) or a control message (sent as JSON text).
#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    /// Bytes, so a frame can be a range of a batch or a snapshot, with no copy.
    Bytes(Bytes),
    Message(ServerMessage),
}

/// One socket that shows a shell. `send` never blocks.
pub trait TerminalClient: Send + Sync {
    fn send(&self, frame: Frame);
}

pub type ClientRef = Arc<dyn TerminalClient>;

pub fn same_client(a: &ClientRef, b: &ClientRef) -> bool {
    std::ptr::eq(Arc::as_ptr(a).cast::<()>(), Arc::as_ptr(b).cast::<()>())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

/// The size of a shell started before any client ever claimed a size. After that, such a shell
/// starts at the last claimed size (`TerminalService::run`).
pub const DEFAULT_SIZE: Size = Size {
    cols: 120,
    rows: 32,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalError {
    /// The task has no workspace (or no task): `WorkspaceConflictError`, a 409.
    NoWorkspace(String),
    NoTerminal(String),
    /// The workspace of the task goes now, so no shell starts in it.
    Removing(String),
    ShellGone {
        task_id: String,
        terminal: String,
    },
    Limit(usize),
    /// The shell could not start.
    Spawn(String),
    /// No task of this id: `TaskNotFoundError`, a 404.
    TaskNotFound(String),
}

impl fmt::Display for TerminalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TerminalError::NoWorkspace(task_id) => write!(f, "{task_id} has no workspace"),
            TerminalError::NoTerminal(task_id) => {
                write!(f, "{task_id} has no open terminal. Start the agent first")
            }
            TerminalError::Removing(task_id) => {
                write!(f, "The workspace of {task_id} is being removed")
            }
            TerminalError::ShellGone { task_id, terminal } => {
                write!(f, "Terminal {terminal} of {task_id} has ended")
            }
            TerminalError::Limit(limit) => {
                write!(f, "At most {limit} terminals can be open. Close one first.")
            }
            TerminalError::Spawn(message) => write!(f, "{message}"),
            TerminalError::TaskNotFound(task_id) => write!(f, "Task {task_id} does not exist"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Until its `replayed` is sent: its live output is dropped, the snapshot has it.
    Snapshot,
    Live,
    /// Its live output is dropped until it is caught up.
    Behind,
}

#[derive(Clone, Debug)]
pub struct ClientState {
    /// Unique per attach, so the detach of an old attach never removes a newer one.
    pub attach: u64,
    pub size: Size,
    /// Set once it claimed the size. Only such clients give the shell their size back.
    pub claimed: bool,
    pub visible: bool,
    pub phase: Phase,
    /// Offsets: the end of the output sent to it, and of the output it acked. `acked_at` is when
    /// its acks last moved on (or it was caught up).
    pub sent: u64,
    pub acked: u64,
    pub acked_at: u64,
    /// The first byte it missed, and when.
    pub behind_from: Option<u64>,
    pub behind_since: u64,
    /// When it last asked for a snapshot.
    pub snapshot_at: u64,
    /// The window of the hidden budget it is in, and the live output it got in it.
    pub budget_from: u64,
    pub budget_bytes: u64,
    /// Hidden and asked for no live output at all (`park`), unlike the hidden budget.
    pub parked: bool,
    /// It came back on screen from parked while behind: its next catch-up does not wait for the
    /// shell to be quiet. A show is one catch-up, not a loop.
    pub show_now: bool,
}

/// A menu that an agent shows: text and Enter would pick one of its lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    /// A permission or a question with options.
    Question,
    /// Claude Code stopped at its plan limit. A line of this menu can cost money.
    PlanLimit,
}

/// A snapshot that waits for a program to finish a synchronized frame.
pub struct SnapshotJob {
    pub clients: Vec<ClientRef>,
    pub timer: Option<TimerId>,
}

/// Input that waits for its turn, see `session_input::write`.
pub struct Input {
    pub data: String,
    pub kind: InputKind,
}

pub type SessionRef = Arc<Mutex<Session>>;

pub struct Session {
    pub task_id: String,
    pub terminal: String,
    /// Random, set when the shell starts, so a client can tell a new shell from the one it had.
    pub shell_id: String,
    pub pty: Box<dyn Pty>,
    /// How the pty reads the process table, taken once: it runs with no session lock held.
    pub processes: Option<TableReader>,
    pub screen: Screen,
    /// The client used last is the last one.
    pub clients: Vec<(ClientRef, ClientState)>,
    pub size: Size,
    /// Bytes of all output frames sent so far.
    pub offset: u64,
    /// Output not sent yet, see `queue_output`.
    pub batch: Vec<u8>,
    pub last_flush_at: Option<u64>,
    pub flush_timer: Option<TimerId>,
    /// The last frames sent, at most OUTPUT_RING_BYTES (or one frame), from offset `ring_start`.
    pub ring: VecDeque<Bytes>,
    pub ring_bytes: usize,
    pub ring_start: u64,
    /// When the shell last had no client, or started; and the timer that trims its ring.
    pub unwatched_since: u64,
    pub trim_timer: Option<TimerId>,
    pub snapshot: Option<SnapshotJob>,
    /// The last snapshot of the screen, until the next output or resize changes the screen: an
    /// attach to an idle shell shares it, with no new serialize of the whole history.
    pub kept_snapshot: Option<Bytes>,
    pub paused: bool,
    /// Output of the last RESYNC_QUIET_WINDOW_MS, to tell when the shell is quiet.
    pub recent: VecDeque<(u64, u64)>,
    pub recent_bytes: u64,
    pub resync_timer: Option<TimerId>,
    pub kill_timer: Option<TimerId>,
    /// Set once the shell is being closed and the SIGKILL went out or is not needed.
    pub kill_done: bool,
    pub exited: bool,
    pub idle_timer: Option<TimerId>,
    pub pending: VecDeque<Input>,
    pub last_write: Option<(u64, InputKind)>,
    /// The owner's last key, from a client `input`. `last_write` cannot serve: daemon writes set
    /// it too.
    pub last_typed_at: Option<u64>,
    /// A guess of the characters in the owner's unsent line, see `typed`.
    pub draft_chars: usize,
    /// The agent may have put a stopped prompt back into its input box, see `note_text_back`.
    pub text_back: bool,
    /// The menu on the agent's screen, see `note_menu`.
    pub menu: Option<Menu>,
    /// The owner's last Enter.
    pub last_enter_at: Option<u64>,
    pub started_at: u64,
    pub last_output_at: Option<u64>,
    pub write_timer: Option<TimerId>,
    /// `NATAMUX_INPUT_TRACE=1`, see `input_trace`, and when it last logged a line.
    pub trace_input: bool,
    pub traced_at: Option<u64>,
    /// The first bytes of a character that the last read cut.
    pub partial: Vec<u8>,
    /// The program in the foreground when the output last went quiet.
    pub program: Option<String>,
    pub scheduler: Arc<Scheduler>,
    /// This session, for its timers.
    pub this: Weak<Mutex<Session>>,
}

impl Session {
    pub fn now(&self) -> u64 {
        self.scheduler.now()
    }

    pub fn client_state(&mut self, client: &ClientRef) -> Option<&mut ClientState> {
        self.clients
            .iter_mut()
            .find(|(known, _)| same_client(known, client))
            .map(|(_, state)| state)
    }

    /// Runs `job` on this session after `delay`, if it still exists then.
    pub fn later(&self, delay: u64, job: impl FnOnce(&mut Session) + Send + 'static) -> TimerId {
        let this = self.this.clone();
        self.scheduler.after(delay, move || {
            if let Some(session) = this.upgrade()
                && let Ok(mut session) = session.lock()
            {
                job(&mut session);
            }
        })
    }
}
