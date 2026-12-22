//! The typing queue (docs/design-delegation.md, sections 3.2, 3.3, 3.6): types the notice,
//! question and answer lines a receiver task is owed into its receiver terminal (3.7), only when
//! that terminal's agent is idle and the owner did not type there in the last 3 s, and records
//! each line as one `notice.typed`. Whether the agent took a line, and why one was not typed, is
//! in `notices_confirm.rs`.
//! What is owed comes from the event logs at each try (`natamux_stages::notices`), never from
//! memory.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use natamux_proto::events::notice_reason::{LOADING, NOT_TAKEN, TYPING, UNSENT_TEXT};
use natamux_proto::events::task_event::StoredEvent;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::notice_messages::add_messages;
use natamux_stages::notice_terminal::recorded_terminal;
use natamux_stages::notices::{
    Act, AgentHere, NOTICE_TYPED, Owed, answer_waited_for, baseline_payload, decide, fold,
    owed_for_parent, owed_for_subtask, typed_payload,
};
use serde_json::{Value, json};

use crate::shared::event_bus::{DaemonMessage, EventBus};
use crate::shared::scheduler::{Scheduler, TimerId};

#[path = "notices_confirm.rs"]
mod confirm;
#[path = "notices_tick.rs"]
mod tick;
pub use tick::Stalls;

/// How long the owner's last key holds a line.
pub const HOLD_MS: u64 = 3_000;

/// Written once the first start with the queue recorded its baseline.
pub const BASELINE_FILE: &str = "delegation-baseline";

/// The terminal a receiver's lines go to, and the state that decides (3.7): the lane state of
/// that terminal's stage when it is in the current step, else the task state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receiver {
    pub terminal: String,
    pub state: TaskState,
}

/// What the queue needs of a receiver's terminals: the daemon's services, or a fake in tests.
pub trait NoticeShells: Send + Sync {
    /// Checks the recorded terminal (none: Terminal 1) and picks the receiver terminal.
    fn receiver(&self, task: &Task, recorded: Option<&str>) -> Receiver;
    fn agent_here(&self, task_id: &str, terminal: &str) -> AgentHere;
    /// The owner's last key in the terminal.
    fn last_typed_at(&self, task_id: &str, terminal: &str) -> Option<u64>;
    /// The owner left unsent text in the terminal's line.
    fn has_draft(&self, task_id: &str, terminal: &str) -> bool;
    /// When the agent in the terminal is ready for typed text; None: ready now.
    fn ready_at(&self, task_id: &str, terminal: &str) -> Option<u64>;
    /// Pastes the line and presses Enter.
    fn paste(&self, task_id: &str, terminal: &str, line: &str) -> Result<(), String>;
    /// Wakes the paused agent with the line as its prompt. False when none is paused there.
    fn wake(&self, task_id: &str, terminal: &str, line: &str) -> Result<bool, String>;
    /// Whether the agent in the terminal has hooks that tell of each prompt it takes.
    fn tells_prompts(&self, task_id: &str, terminal: &str) -> bool;
    /// The program in front of the terminal's shell; None: the shell itself, or not known.
    fn program(&self, task_id: &str, terminal: &str) -> Option<String>;
}

/// What the queue needs of the tasks: the task service, or a fake in tests.
pub trait NoticeTasks: Send + Sync {
    /// None when the task is gone.
    fn task(&self, task_id: &str) -> Option<Task>;
    fn tasks(&self) -> Vec<Task>;
    fn subtasks(&self, task_id: &str) -> Vec<Task>;
    fn events(&self, task_id: &str) -> Vec<StoredEvent>;
    /// Appends a `notice.*` event to the task's log.
    fn record(&self, task_id: &str, kind: &str, payload: Value) -> Result<(), String>;
}

pub struct NoticeOptions {
    pub scheduler: Arc<Scheduler>,
    pub bus: Arc<EventBus>,
    pub shells: Arc<dyn NoticeShells>,
    pub tasks: Arc<dyn NoticeTasks>,
    pub data_dir: PathBuf,
    /// None: no notices of stalled subtasks, and no tick.
    pub stalls: Option<Stalls>,
}

/// A typed line that waits for its prompt hook (3.8).
struct Wait {
    number: u64,
    terminal: String,
    /// Gives up.
    timer: TimerId,
}

#[derive(Default)]
struct State {
    subscription: Option<u64>,
    /// The hold timer of each receiver (3.3).
    timers: HashMap<String, TimerId>,
    tick: Option<TimerId>,
    /// By receiver. No other line goes in meanwhile.
    waits: HashMap<String, Wait>,
    /// The `number` of the newest wait.
    last_wait: u64,
    /// One lock per receiver: derive, decide, act and record happen under it.
    gates: HashMap<String, Arc<Mutex<()>>>,
    stopped: bool,
}

/// Why a line waits, and when to try again; None: at the next event.
struct Held {
    reason: &'static str,
    until: Option<u64>,
}

/// What a try does with what a receiver is owed.
struct Plan {
    terminal: String,
    state: TaskState,
    act: Act,
    held: Option<Held>,
}

pub struct NoticeQueue {
    options: NoticeOptions,
    state: Mutex<State>,
    this: Weak<NoticeQueue>,
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl NoticeQueue {
    pub fn new(options: NoticeOptions) -> Arc<NoticeQueue> {
        Arc::new_cyclic(|this| NoticeQueue {
            options,
            state: Mutex::new(State::default()),
            this: this.clone(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        guard(&self.state)
    }

    /// Records the baseline on the first start, listens to task changes, and tries every task
    /// that may be owed something (the start pass).
    pub fn start(&self) {
        self.state().stopped = false;
        self.baseline_once();
        let this = self.this.clone();
        let id = self.options.bus.subscribe(move |message| {
            if let Some(this) = this.upgrade() {
                this.on_message(message);
            }
        });
        self.state().subscription = Some(id);
        let mut receivers = BTreeSet::new();
        for task in self.options.tasks.tasks() {
            // Every open task: one with no parent may be owed the prompt of a start.
            if task.parent_id.is_some() || !task.state.is_finished() {
                receivers.insert(task.id);
            }
            receivers.extend(task.parent_id);
        }
        for receiver in receivers {
            self.later(&receiver);
        }
        self.arm();
    }

    /// No try runs after this. Waits for a try that holds a receiver's lock, so a typed line is
    /// recorded before the daemon exits (3.6).
    pub fn stop(&self) {
        let gates: Vec<Arc<Mutex<()>>> = {
            let mut state = self.state();
            state.stopped = true;
            if let Some(id) = state.subscription.take() {
                self.options.bus.unsubscribe(id);
            }
            for (_, timer) in state.timers.drain() {
                self.options.scheduler.cancel(timer);
            }
            self.options.scheduler.clear(&mut state.tick);
            for (_, wait) in state.waits.drain() {
                self.options.scheduler.cancel(wait.timer);
            }
            state.gates.values().cloned().collect()
        };
        for gate in gates {
            drop(guard(&gate));
        }
    }

    fn on_message(&self, message: &DaemonMessage) {
        let DaemonMessage::TaskUpdated {
            task,
            event,
            accepted,
            ..
        } = message
        else {
            return;
        };
        // A merge after the subtask was done is refused, but the parent is owed a line for it.
        if !accepted && event.kind != "pr.merged" {
            return;
        }
        // The queue's own records need no try: it runs one itself after `notice.unconfirmed`.
        if event.kind.starts_with("notice.") {
            return;
        }
        self.later(&task.id);
        if let Some(parent) = &task.parent_id {
            self.later(parent);
        }
    }

    /// A try off the caller's thread: a bus listener or a timer must not wait for a paste.
    fn later(&self, receiver: &str) {
        let this = self.this.clone();
        let receiver = receiver.to_string();
        self.options.scheduler.off_thread(move || {
            if let Some(this) = this.upgrade() {
                this.try_for(&receiver);
            }
        });
    }

    fn gate(&self, receiver: &str) -> Option<Arc<Mutex<()>>> {
        let mut state = self.state();
        if state.stopped {
            return None;
        }
        let gate = state.gates.entry(receiver.to_string()).or_default();
        Some(Arc::clone(gate))
    }

    /// One try for a receiver: derive what is owed, decide, type, record.
    pub fn try_for(&self, receiver: &str) {
        let Some(gate) = self.gate(receiver) else {
            return;
        };
        let _held = guard(&gate);
        let busy = {
            let state = self.state();
            state.stopped || state.waits.contains_key(receiver)
        };
        if busy {
            return;
        }
        let tasks = &self.options.tasks;
        let Some(task) = tasks.task(receiver) else {
            return;
        };
        let events = tasks.events(receiver);
        let subtasks = self.with_events(receiver);
        let mut owed = owed_of(&task, &events, &subtasks);
        self.add_stalls(&mut owed, &events, &subtasks);
        if owed.is_empty() {
            return;
        }
        let plan = self.plan(&task, &events, &subtasks, &owed);
        if plan.act == Act::Record && !task.state.is_finished() && !owed.messages.is_empty() {
            // No agent is there to read it: a message waits for the next one.
            self.note_held(receiver, &events, self.not_typed(receiver, &plan).0);
            owed.messages.clear();
            if owed.is_empty() {
                return;
            }
        }
        let Some(held) = &plan.held else {
            self.act(receiver, &plan, &owed, &events);
            return;
        };
        self.note_held(receiver, &events, held.reason);
        if let Some(at) = held.until {
            self.try_at(receiver, at);
        }
    }

    fn plan(
        &self,
        task: &Task,
        events: &[StoredEvent],
        subtasks: &[(Task, Vec<StoredEvent>)],
        owed: &Owed,
    ) -> Plan {
        let receiver = task.id.as_str();
        let shells = &self.options.shells;
        let recorded = recorded_terminal(events, subtasks, owed);
        let Receiver { terminal, state } = shells.receiver(task, recorded.as_deref());
        let agent = match state {
            TaskState::Idle | TaskState::NeedsInput => shells.agent_here(receiver, &terminal),
            _ => AgentHere::None,
        };
        let waited_for = answer_waited_for(events, owed);
        let act = decide(state, agent, waited_for);
        let would_type = decide(state, AgentHere::Running, waited_for) == Act::Paste;
        let held = if agent == AgentHere::Waiting && would_type {
            // No bus message may come when the agent is back and ready, so try again then.
            let now = self.options.scheduler.now();
            let ready = shells.ready_at(receiver, &terminal).filter(|at| *at > now);
            Some(Held {
                reason: LOADING,
                until: Some(ready.unwrap_or(now + HOLD_MS)),
            })
        } else {
            match act {
                Act::Paste | Act::Wake => self.held_by_owner(receiver, &terminal),
                Act::Hold => Some(Held {
                    reason: state.name(),
                    until: None,
                }),
                Act::Record => None,
            }
        };
        Plan {
            terminal,
            state,
            act,
            held,
        }
    }

    /// The subtasks of a task, each with its log.
    fn with_events(&self, task_id: &str) -> Vec<(Task, Vec<StoredEvent>)> {
        let tasks = &self.options.tasks;
        let subtasks = tasks.subtasks(task_id).into_iter();
        subtasks
            .map(|subtask| {
                let events = tasks.events(&subtask.id);
                (subtask, events)
            })
            .collect()
    }

    /// When the owner's typing lets a line through: 3 s after the last key. Unsent text holds
    /// too, as a paste would join it and Enter would send both: the queue looks again every 3 s.
    /// None: not held.
    fn held_by_owner(&self, receiver: &str, terminal: &str) -> Option<Held> {
        let shells = &self.options.shells;
        let now = self.options.scheduler.now();
        let typed = shells.last_typed_at(receiver, terminal);
        let free_at = typed
            .map(|at| at.saturating_add(HOLD_MS))
            .filter(|at| *at > now);
        if shells.has_draft(receiver, terminal) {
            return Some(Held {
                reason: UNSENT_TEXT,
                until: Some(free_at.unwrap_or(now + HOLD_MS)),
            });
        }
        free_at.map(|at| Held {
            reason: TYPING,
            until: Some(at),
        })
    }

    /// One timer per receiver, which tries again at `at`.
    fn try_at(&self, receiver: &str, at: u64) {
        let scheduler = &self.options.scheduler;
        let now = scheduler.now();
        let this = self.this.clone();
        let id = receiver.to_string();
        let timer = scheduler.after(at.saturating_sub(now), move || {
            if let Some(this) = this.upgrade() {
                this.state().timers.remove(&id);
                this.later(&id);
            }
        });
        let mut state = self.state();
        if state.stopped {
            scheduler.cancel(timer);
        } else if let Some(old) = state.timers.insert(receiver.to_string(), timer) {
            scheduler.cancel(old);
        }
    }

    /// Types first and records right after; a failed paste or wake records only why, so the line
    /// stays owed for the next trigger.
    fn act(&self, receiver: &str, plan: &Plan, owed: &Owed, events: &[StoredEvent]) {
        let Some(how) = plan.act.how() else {
            return;
        };
        let line = fold(owed);
        let shells = &self.options.shells;
        let terminal = plan.terminal.as_str();
        if plan.act == Act::Paste && shells.tells_prompts(receiver, terminal) {
            self.await_prompt(receiver, terminal);
        }
        let typed = match plan.act {
            Act::Paste => shells.paste(receiver, terminal, &line).map(|()| true),
            Act::Wake => shells.wake(receiver, terminal, &line),
            Act::Record | Act::Hold => Ok(true),
        };
        let failure = match typed {
            Ok(true) => {
                let mut payload = typed_payload(owed, how);
                if plan.act == Act::Record {
                    let (reason, program) = self.not_typed(receiver, plan);
                    payload["reason"] = json!(reason);
                    if let Some(program) = program {
                        payload["program"] = json!(program);
                    }
                }
                match self.options.tasks.record(receiver, NOTICE_TYPED, payload) {
                    Ok(()) => return,
                    Err(error) => format!("The notice in {receiver} is not logged: {error}"),
                }
            }
            Ok(false) => {
                self.note_held(receiver, events, NOT_TAKEN);
                format!("No paused agent in {receiver}/{terminal} took the notice; it waits")
            }
            Err(error) => {
                self.note_held(receiver, events, NOT_TAKEN);
                format!("The notice for {receiver} is not typed: {error}")
            }
        };
        // With no record of this line, an unconfirmed one would count for the line before it.
        self.end_wait(receiver);
        eprintln!("{failure}");
    }

    /// The first start with the queue: each parent records its current subtask states and old
    /// questions as seen, so no old state is typed (3.6). Then the file says it is done.
    fn baseline_once(&self) {
        let file = self.options.data_dir.join(BASELINE_FILE);
        if file.exists() {
            return;
        }
        let tasks = &self.options.tasks;
        let parents: BTreeSet<String> = tasks
            .tasks()
            .into_iter()
            .filter_map(|task| task.parent_id)
            .filter(|parent| tasks.task(parent).is_some())
            .collect();
        let mut all_logged = true;
        for parent in parents {
            let subtasks = self.with_events(&parent);
            if let Err(error) = tasks.record(&parent, NOTICE_TYPED, baseline_payload(&subtasks)) {
                eprintln!("The notice baseline of {parent} is not logged: {error}");
                all_logged = false;
            }
        }
        // A failed record tries the whole baseline again at the next start.
        if all_logged && let Err(error) = std::fs::write(&file, "1\n") {
            eprintln!("{} is not written: {error}", file.display());
        }
    }
}

/// What a receiver is owed: messages, answers as a subtask, notices and questions as a parent.
fn owed_of(task: &Task, events: &[StoredEvent], subtasks: &[(Task, Vec<StoredEvent>)]) -> Owed {
    let mut owed = Owed::default();
    if task.parent_id.is_some() {
        owed.extend(owed_for_subtask(task, events));
    }
    add_messages(&mut owed, task, events);
    if !subtasks.is_empty() {
        owed.extend(owed_for_parent(events, subtasks));
    }
    owed
}

#[cfg(test)]
#[path = "notices_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "notices_confirm_tests.rs"]
mod confirm_tests;

#[cfg(test)]
#[path = "notices_start_tests.rs"]
mod start_tests;

#[cfg(test)]
#[path = "notices_store_tests.rs"]
mod store_tests;

#[cfg(test)]
#[path = "notices_questions_tests.rs"]
mod questions_tests;

#[cfg(test)]
#[path = "notices_terminal_tests.rs"]
mod terminal_tests;
