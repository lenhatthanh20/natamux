//! The lane of the terminal lists (`GET /tasks/:id/terminals`), beside the reads of the other
//! parts (T-0420). A stage that ends closes its shell and the next one opens a new shell: the
//! panes follow only once the list is read again, so that read must not wait for the task list,
//! the diff stats or the lists of other tasks. The lists of different tasks are read at the same
//! time; one task has one read at a time, and a change that comes meanwhile makes one more read
//! after it, so the last change is never lost.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use futures::StreamExt;
use futures::channel::mpsc::UnboundedSender;
use futures::stream::FuturesUnordered;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::config::Config;
use crate::error::ClientError;
use crate::events::stale::{DashboardEvent, Halt, Retry, send, timed};
use crate::terminals;

/// What `live::follow` asks of the lane.
enum Ask {
    Read(String),
    Shown(BTreeSet<String>),
}

/// The lane of one `/events` socket. It ends when this is dropped.
pub(crate) struct TerminalLists {
    asks: mpsc::UnboundedSender<Ask>,
}

/// Why the lane stopped: the daemon refused the token, or the app is gone.
pub(crate) type Halts = mpsc::UnboundedReceiver<Halt>;

impl TerminalLists {
    /// Must be called inside the runtime.
    pub fn start(
        config: Arc<Config>,
        events: UnboundedSender<DashboardEvent>,
        shown: BTreeSet<String>,
    ) -> (TerminalLists, Halts) {
        let (asks, asked) = mpsc::unbounded_channel();
        let (halt, halts) = mpsc::unbounded_channel();
        tokio::spawn(run(config, events, shown, asked, halt));
        (TerminalLists { asks }, halts)
    }

    /// Reads the list of a shown task: now, or once more after the read that runs.
    pub fn read(&self, task_id: String) {
        let _ = self.asks.send(Ask::Read(task_id));
    }

    pub fn read_all(&self, task_ids: impl IntoIterator<Item = String>) {
        for task_id in task_ids {
            self.read(task_id);
        }
    }

    /// The tasks the app shows now. Told before the read of a task that is new in them.
    pub fn show(&self, shown: &BTreeSet<String>) {
        let _ = self.asks.send(Ask::Shown(shown.clone()));
    }
}

/// The halt of the lane. Never ends while the lane runs well.
pub(crate) async fn halted(halts: &mut Halts) -> Halt {
    match halts.recv().await {
        Some(halt) => halt,
        None => std::future::pending().await,
    }
}

async fn run(
    config: Arc<Config>,
    events: UnboundedSender<DashboardEvent>,
    shown: BTreeSet<String>,
    mut asked: mpsc::UnboundedReceiver<Ask>,
    halt: mpsc::UnboundedSender<Halt>,
) {
    let mut reads = ListReads::new(shown);
    let mut running = FuturesUnordered::new();
    loop {
        let due = reads.next_due();
        let mut start = Vec::new();
        tokio::select! {
            ask = asked.recv() => match ask {
                // `follow` returned: the socket is gone.
                None => return,
                Some(Ask::Read(task_id)) => {
                    if reads.ask(&task_id, Instant::now()) {
                        start.push(task_id);
                    }
                }
                Some(Ask::Shown(shown)) => reads.show(shown),
            },
            Some(ended) = running.next() => {
                // The type of `running` is only known from the push below.
                let (task_id, outcome): (String, Result<bool, Halt>) = ended;
                match outcome {
                    Ok(answered) => {
                        if reads.ended(&task_id, answered) {
                            start.push(task_id);
                        }
                    }
                    Err(reason) => {
                        let _ = halt.send(reason);
                        return;
                    }
                }
            }
            () = tokio::time::sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                start = reads.due(Instant::now());
            }
        }
        for task_id in start {
            running.push(read_one(&config, &events, task_id));
        }
    }
}

/// One read. Ok(false): no answer, so the list stays out of date and is read again later. A read
/// that fails on its own, such as the list of a task just deleted, counts as answered.
async fn read_one(
    config: &Config,
    events: &UnboundedSender<DashboardEvent>,
    task_id: String,
) -> (String, Result<bool, Halt>) {
    let part = format!("terminals:{task_id}");
    let read = terminals::api::list_terminals(config, &task_id);
    let outcome = match timed(&part, events, read).await {
        Ok(terminals) => {
            let event = DashboardEvent::Terminals {
                task_id: task_id.clone(),
                terminals,
            };
            send(events, event).map(|()| true)
        }
        Err(ClientError::Unauthorized) => Err(Halt::Refused),
        Err(ClientError::Unreachable { .. }) => Ok(false),
        Err(_) => Ok(true),
    };
    (task_id, outcome)
}

#[derive(Default)]
struct ListRead {
    reading: bool,
    /// Read once more: a change came while the read ran, or the read got no answer.
    again: bool,
    /// The wait after reads with no answer.
    retry: Option<Retry>,
}

/// Which lists are read now and which wait, by task id.
pub(crate) struct ListReads {
    shown: BTreeSet<String>,
    tasks: BTreeMap<String, ListRead>,
}

impl ListReads {
    pub fn new(shown: BTreeSet<String>) -> ListReads {
        ListReads {
            shown,
            tasks: BTreeMap::new(),
        }
    }

    /// True: start the read now. False: a read runs, or the list waits after a read with no
    /// answer; it is read again after that.
    pub fn ask(&mut self, task_id: &str, now: Instant) -> bool {
        let read = self.tasks.entry(task_id.to_string()).or_default();
        let waits = read.retry.is_some_and(|retry| now < retry.not_before);
        if read.reading || waits {
            read.again = true;
            return false;
        }
        read.reading = true;
        read.again = false;
        true
    }

    /// The read of a task ended. True: a change came meanwhile, start the next read now. A task
    /// that is no longer shown is read no more, so it does not keep the lane waking up.
    pub fn ended(&mut self, task_id: &str, answered: bool) -> bool {
        let Some(read) = self.tasks.get_mut(task_id) else {
            return false;
        };
        read.reading = false;
        if !self.shown.contains(task_id) {
            self.tasks.remove(task_id);
            return false;
        }
        if !answered {
            // A daemon that is not answering must not be asked at once again.
            read.retry = Some(Retry::after(read.retry));
            read.again = true;
            return false;
        }
        read.retry = None;
        if read.again {
            read.again = false;
            read.reading = true;
            return true;
        }
        self.tasks.remove(task_id);
        false
    }

    fn waiting(read: &ListRead) -> Option<Instant> {
        let retry = read.retry.filter(|_| read.again && !read.reading)?;
        Some(retry.not_before)
    }

    /// When the first list that waits after a read with no answer is read again.
    pub fn next_due(&self) -> Option<Instant> {
        self.tasks.values().filter_map(Self::waiting).min()
    }

    /// The lists whose wait is over: their reads start now.
    pub fn due(&mut self, now: Instant) -> Vec<String> {
        let mut start = Vec::new();
        for (task_id, read) in &mut self.tasks {
            if Self::waiting(read).is_some_and(|at| at <= now) {
                read.reading = true;
                read.again = false;
                start.push(task_id.clone());
            }
        }
        start
    }

    pub fn show(&mut self, shown: BTreeSet<String>) {
        self.tasks
            .retain(|task_id, read| read.reading || shown.contains(task_id));
        self.shown = shown;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn reads(shown: &[&str]) -> ListReads {
        ListReads::new(shown.iter().map(|id| id.to_string()).collect())
    }

    #[test]
    fn the_lists_of_two_tasks_are_read_at_the_same_time() {
        let mut reads = reads(&["T-1", "T-2"]);
        let now = Instant::now();
        assert!(reads.ask("T-1", now));
        assert!(reads.ask("T-2", now));
    }

    #[test]
    fn changes_while_a_list_is_read_make_one_more_read_after_it() {
        let mut reads = reads(&["T-1"]);
        let now = Instant::now();
        assert!(reads.ask("T-1", now));
        assert!(!reads.ask("T-1", now));
        assert!(!reads.ask("T-1", now));
        assert!(reads.ended("T-1", true), "the last change was lost");
        assert!(!reads.ended("T-1", true), "more than one read followed");
        assert!(reads.ask("T-1", now));
    }

    #[test]
    fn a_read_with_no_answer_waits_and_is_read_again() {
        let mut reads = reads(&["T-1", "T-2"]);
        let now = Instant::now();
        assert!(reads.ask("T-1", now));
        assert!(!reads.ended("T-1", false));
        let due = reads.next_due();
        assert!(due.is_some_and(|at| at > now));
        // A change before its time does not ask the daemon again; another task is not held.
        assert!(!reads.ask("T-1", now));
        assert!(reads.ask("T-2", now));
        assert!(reads.due(now).is_empty());
        let later = now + Duration::from_secs(60);
        assert_eq!(reads.due(later), ["T-1"]);
        assert_eq!(reads.next_due(), None);
        assert!(!reads.ended("T-1", true));
        // The wait is over with the answer.
        assert!(reads.ask("T-1", later));
    }

    #[test]
    fn a_task_no_longer_shown_is_not_read_again() {
        let mut reads = reads(&["T-1", "T-2"]);
        let now = Instant::now();
        assert!(reads.ask("T-1", now));
        assert!(!reads.ask("T-1", now));
        assert!(reads.ask("T-2", now));
        assert!(!reads.ended("T-2", false));
        reads.show(BTreeSet::new());
        assert_eq!(
            reads.next_due(),
            None,
            "a hidden task keeps the lane waking"
        );
        assert!(!reads.ended("T-1", true));
        assert!(reads.tasks.is_empty());
    }
}
