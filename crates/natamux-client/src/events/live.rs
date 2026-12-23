//! The live dashboard data: each part is read again whenever `/events` says it changed, as the
//! dashboard's live feed does.

use std::collections::BTreeSet;
use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use async_tungstenite::WebSocketStream;
use async_tungstenite::tokio::{ConnectStream, connect_async};
use async_tungstenite::tungstenite::client::IntoClientRequest;
use async_tungstenite::tungstenite::http::HeaderValue;
use async_tungstenite::tungstenite::http::header::AUTHORIZATION;
use async_tungstenite::tungstenite::{self, Message};
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures::{FutureExt, StreamExt};
use natamux_proto::tasks::task::Task;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::config::Config;
use crate::error::ClientError;
use crate::events::stale::{DashboardEvent, Halt, Stale, send, shells_of, task_events_of};
use crate::events::task_body::{Head, merge_task};
use crate::events::terminal_lists::{TerminalLists, halted};
use crate::terminals::backoff::reconnect_delay;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskListEvent {
    Tasks(Vec<Task>),
    Status(LinkStatus),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkStatus {
    Connecting,
    Live,
    /// Lost or not reachable; tries again by itself.
    Reconnecting(ClientError),
    /// The daemon refused the token. Trying again would not help.
    Refused,
}

/// How often the feed reads by itself. The defaults are the dashboard's.
#[derive(Clone, Copy, Debug)]
pub struct FeedTimes {
    /// At most one diff stats read per this time for `workspace.dirty` (`DIFFSTATS_EVERY_MS`).
    pub diff_stats_every: Duration,
    /// Jobs, activity, diff stats, usage and the task list, for what the socket missed
    /// (`FALLBACK_POLL_MS`).
    pub fallback_every: Duration,
    /// The terminal rows of the tasks the app shows.
    pub terminals_every: Duration,
}

impl Default for FeedTimes {
    fn default() -> Self {
        FeedTimes {
            diff_stats_every: Duration::from_secs(15),
            fallback_every: Duration::from_secs(60),
            terminals_every: Duration::from_secs(5 * 60),
        }
    }
}

/// The feed's events, and where the app says which tasks show terminal rows.
pub struct DashboardFeed {
    pub events: UnboundedReceiver<DashboardEvent>,
    pub terminals: TerminalRows,
}

/// The tasks whose terminals the app shows. The feed reads a task's terminals when it is added
/// here, on its `shells.changed` and when it moves to another stage, each at once
/// (`terminal_lists.rs`), and every `terminals_every`.
pub struct TerminalRows {
    shown: watch::Sender<BTreeSet<String>>,
    active: watch::Sender<bool>,
}

impl TerminalRows {
    /// Whether an app window is active. Inactive, the fallback poll waits; it reads once at
    /// once when the app turns active again. Active is the start value.
    pub fn set_active(&self, active: bool) {
        self.active.send_if_modified(|now| {
            let changed = *now != active;
            *now = active;
            changed
        });
    }

    pub fn show(&self, task_ids: impl IntoIterator<Item = String>) {
        let ids: BTreeSet<String> = task_ids.into_iter().collect();
        self.shown.send_if_modified(|shown| {
            let changed = *shown != ids;
            *shown = ids;
            changed
        });
    }
}

pub fn watch_dashboard(
    runtime: &tokio::runtime::Handle,
    config: Arc<Config>,
    times: FeedTimes,
) -> DashboardFeed {
    let (events, receiver) = unbounded();
    let (rows, shown) = watch::channel(BTreeSet::new());
    let (active_tx, active) = watch::channel(true);
    runtime.spawn(run(config, times, events, shown, active));
    DashboardFeed {
        events: receiver,
        terminals: TerminalRows {
            shown: rows,
            active: active_tx,
        },
    }
}

/// Only the task list of the dashboard feed, for callers that show nothing else.
pub fn watch(
    runtime: &tokio::runtime::Handle,
    config: Arc<Config>,
) -> UnboundedReceiver<TaskListEvent> {
    let (events, receiver) = unbounded();
    let mut feed = watch_dashboard(runtime, config, FeedTimes::default());
    runtime.spawn(async move {
        // The last list, so one task from the feed still gives a whole list.
        let mut list: Option<Vec<Task>> = None;
        while let Some(event) = feed.events.next().await {
            let event = match event {
                DashboardEvent::Tasks(tasks) => {
                    list = Some(tasks.clone());
                    TaskListEvent::Tasks(tasks)
                }
                DashboardEvent::TaskChanged(task) => match &mut list {
                    Some(tasks) => {
                        merge_task(tasks, *task);
                        TaskListEvent::Tasks(tasks.clone())
                    }
                    // The first list read brings it.
                    None => continue,
                },
                DashboardEvent::Status(status) => TaskListEvent::Status(status),
                _ if events.is_closed() => return,
                _ => continue,
            };
            if events.unbounded_send(event).is_err() {
                return;
            }
        }
    });
    receiver
}

async fn run(
    config: Arc<Config>,
    times: FeedTimes,
    events: UnboundedSender<DashboardEvent>,
    mut shown: watch::Receiver<BTreeSet<String>>,
    mut active: watch::Receiver<bool>,
) {
    if send(&events, DashboardEvent::Status(LinkStatus::Connecting)).is_err() {
        return;
    }
    let mut tries: u32 = 0;
    loop {
        let halt = match follow(&config, times, &events, &mut shown, &mut active, &mut tries).await
        {
            Ok(never) => match never {},
            Err(halt) => halt,
        };
        let reason = match halt {
            Halt::AppGone => return,
            Halt::Refused => {
                let _ = send(&events, DashboardEvent::Status(LinkStatus::Refused));
                return;
            }
            Halt::Lost(reason) => reason,
        };
        let status = DashboardEvent::Status(LinkStatus::Reconnecting(reason));
        if send(&events, status).is_err() {
            return;
        }
        tokio::time::sleep(reconnect_delay(tries, fastrand::f64())).await;
        tries = tries.saturating_add(1);
    }
}

/// One `/events` socket, until it is lost. Each burst of changes is one read per part: while
/// reads run, new messages are taken from the socket and held, and they join the next reads. The
/// terminal lists have a lane of their own (`terminal_lists.rs`): a `shells.changed` or a move of
/// a shown task goes to it at once, also while a round of reads runs. Task messages do not wait for
/// a round either: their events go out at once (T-0437), and again when the held message is noted
/// after the round, so a task list read that ran meanwhile cannot leave the older task.
async fn follow(
    config: &Arc<Config>,
    times: FeedTimes,
    events: &UnboundedSender<DashboardEvent>,
    shown: &mut watch::Receiver<BTreeSet<String>>,
    active: &mut watch::Receiver<bool>,
    tries: &mut u32,
) -> Result<Infallible, Halt> {
    let mut socket = connect(config).await?;
    // Subscribed first, then read: a change in between is not lost.
    let mut rows = shown.borrow_and_update().clone();
    let mut stale = Stale::everything(&rows);
    let (lists, mut halts) = TerminalLists::start(config.clone(), events.clone(), rows.clone());
    let mut live = false;
    let mut next_poll = Instant::now() + times.fallback_every;
    let mut next_rows = Instant::now() + times.terminals_every;
    let mut rows_open = true;
    let mut active_open = true;
    // A poll that came due while the app was inactive; it runs when the app turns active.
    let mut poll_skipped = false;
    active.borrow_and_update();
    let gone = || {
        Halt::Lost(ClientError::Unreachable {
            url: config.base_url.clone(),
            reason: "the event socket closed".into(),
        })
    };
    loop {
        // The messages that came while the round ran.
        let mut held = Vec::new();
        {
            let round = stale.read(config, times.diff_stats_every, &mut live, events);
            tokio::pin!(round);
            loop {
                tokio::select! {
                    done = &mut round => {
                        done?;
                        break;
                    }
                    frame = socket.next() => {
                        if let Some(text) = text_of(frame).map_err(|()| gone())? {
                            hold(text, &rows, &lists, events, &mut held)?;
                        }
                    }
                    changed = shown.changed(), if rows_open => match changed {
                        Ok(()) => show_rows(shown, &mut rows, &lists),
                        Err(_) => rows_open = false,
                    },
                    halt = halted(&mut halts) => return Err(halt),
                }
            }
        }
        if live {
            *tries = 0;
        }
        // After the round, as before the lane: a connect, a `resync` and the poll.
        lists.read_all(std::mem::take(&mut stale.terminals));
        let noted = !held.is_empty();
        for (text, head) in held {
            note(&mut stale, &text, head, &rows, events)?;
        }
        let wake = [
            Some(next_poll),
            Some(next_rows),
            stale.due(times.diff_stats_every),
            // What was held is read now, and the timers still get their turn.
            noted.then(Instant::now),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(next_poll);
        tokio::select! {
            frame = socket.next() => {
                let mut changed = Vec::new();
                let mut next = Some(frame);
                // Messages that are already here join these reads.
                while let Some(frame) = next {
                    if let Some(text) = text_of(frame).map_err(|()| gone())? {
                        // Parsed once for every question the feed has of it.
                        let head = Head::parse(&text);
                        changed.extend(head.as_ref().and_then(|head| shells_of(head, &rows)));
                        note(&mut stale, &text, head, &rows, events)?;
                    }
                    next = socket.next().now_or_never();
                }
                // The task ids first, then the lists read for them.
                stale.send_passed(events)?;
                lists.read_all(changed);
            }
            () = tokio::time::sleep_until(wake) => {
                let now = Instant::now();
                if now >= next_poll {
                    if *active.borrow() {
                        stale.poll();
                    } else {
                        poll_skipped = true;
                    }
                    next_poll = now + times.fallback_every;
                }
                if now >= next_rows {
                    stale.terminals.extend(rows.iter().cloned());
                    next_rows = now + times.terminals_every;
                }
            }
            changed = active.changed(), if active_open => match changed {
                Ok(()) => {
                    if *active.borrow_and_update() && poll_skipped {
                        stale.poll();
                        poll_skipped = false;
                        next_poll = Instant::now() + times.fallback_every;
                    }
                }
                // The app let go of its TerminalRows: it stays as it was.
                Err(_) => active_open = false,
            },
            changed = shown.changed(), if rows_open => match changed {
                Ok(()) => show_rows(shown, &mut rows, &lists),
                // The app let go of its TerminalRows: the rows stay as they are.
                Err(_) => rows_open = false,
            },
            halt = halted(&mut halts) => return Err(halt),
        }
        if events.is_closed() {
            return Err(Halt::AppGone);
        }
    }
}

/// A message that came while a round runs: its terminal lists and task events go out now, and
/// it is noted after the round.
fn hold(
    text: String,
    rows: &BTreeSet<String>,
    lists: &TerminalLists,
    events: &UnboundedSender<DashboardEvent>,
    held: &mut Vec<(String, Option<Head>)>,
) -> Result<(), Halt> {
    let head = Head::parse(&text);
    // The list may come before the task id of its message here: the id goes out with the next
    // round.
    lists.read_all(head.as_ref().and_then(|head| shells_of(head, rows)));
    // A copy: the held message gives its task again when it is noted after the round.
    if let Some((now, _)) = head.clone().and_then(task_events_of) {
        for event in now {
            send(events, event)?;
        }
    }
    held.push((text, head));
    Ok(())
}

/// The app shows other tasks: the lists of the new ones are read at once.
fn show_rows(
    shown: &mut watch::Receiver<BTreeSet<String>>,
    rows: &mut BTreeSet<String>,
    lists: &TerminalLists,
) {
    let now_shown = shown.borrow_and_update().clone();
    lists.show(&now_shown);
    lists.read_all(now_shown.difference(rows).cloned());
    *rows = now_shown;
}

async fn connect(config: &Config) -> Result<WebSocketStream<ConnectStream>, Halt> {
    // The header, never `?token=`: a URL ends up in logs and proxies (S-15).
    let url = config.ws_url("/events").map_err(Halt::Lost)?;
    let lost = |reason: String| {
        Halt::Lost(ClientError::Unreachable {
            url: config.base_url.clone(),
            reason,
        })
    };
    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|e| lost(e.to_string()))?;
    let bearer = HeaderValue::from_str(&format!("Bearer {}", config.token))
        .map_err(|e| lost(e.to_string()))?;
    request.headers_mut().insert(AUTHORIZATION, bearer);
    match connect_async(request).await {
        Ok((socket, _)) => Ok(socket),
        Err(tungstenite::Error::Http(response)) if response.status().as_u16() == 401 => {
            Err(Halt::Refused)
        }
        Err(error) => Err(Halt::Lost(ClientError::Unreachable {
            url: config.base_url.clone(),
            reason: error.to_string(),
        })),
    }
}

/// The text of one frame; None for a frame that carries no message. Err: the socket is gone.
fn text_of(frame: Option<Result<Message, tungstenite::Error>>) -> Result<Option<String>, ()> {
    match frame {
        Some(Ok(Message::Text(text))) => Ok(Some(text.as_str().to_string())),
        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => Err(()),
        Some(Ok(_)) => Ok(None),
    }
}

/// Notes one message; a workspace step goes on at once.
fn note(
    stale: &mut Stale,
    text: &str,
    head: Option<Head>,
    shown: &BTreeSet<String>,
    events: &UnboundedSender<DashboardEvent>,
) -> Result<(), Halt> {
    match head.and_then(|head| stale.note_head(text, head, shown)) {
        Some(step) => send(events, DashboardEvent::WorkspaceStep(step)),
        None => Ok(()),
    }
}
