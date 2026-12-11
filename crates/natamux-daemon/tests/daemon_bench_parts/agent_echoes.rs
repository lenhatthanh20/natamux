//! The echo of a typed shell while 29 agents print, each shown in an acking pane (T-0210).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use natamux_daemon::terminals::service::AttachOptions;
use natamux_daemon::terminals::types::{ClientRef, Frame, TerminalClient};
use natamux_proto::terminals::messages::{ACK_EVERY_BYTES, ServerMessage};

use super::{AGENTS, COLS, ECHOES, Echoes, FLOODING, Sink, TASK, echoes, emit, ms, setup, size};

/// An agent's TUI redraws this often, and scrolls a long answer this often.
const AGENT_FRAME_MS: u64 = 100;
const AGENT_SCROLL_EVERY: u64 = 20;

/// What an acking dashboard owes the daemon.
#[derive(Default)]
struct AckState {
    live: bool,
    got: u64,
    acked: u64,
    due: Option<u64>,
}

/// A shown pane that parses at once. Like the app, it acks every ACK_EVERY_BYTES and at the end
/// of a catch-up. The service holds the session's lock while it sends, so the ack waits in `due`.
#[derive(Default)]
struct Acking(Mutex<AckState>);

impl TerminalClient for Acking {
    fn send(&self, frame: Frame) {
        let mut state = self.0.lock().unwrap();
        match frame {
            Frame::Message(ServerMessage::Replayed { offset }) => {
                state.live = true;
                state.got = offset;
                state.acked = offset;
                state.due = Some(offset);
            }
            Frame::Bytes(bytes) if state.live => {
                state.got += bytes.len() as u64;
                if state.got - state.acked >= ACK_EVERY_BYTES {
                    state.acked = state.got;
                    state.due = Some(state.got);
                }
            }
            _ => {}
        }
    }
}

/// One redraw of an agent's TUI: a synchronized frame of 20 coloured rows over the last ones.
fn agent_frame(tick: u64) -> Vec<u8> {
    let mut text = String::from("\x1b[?2026h\x1b[20A");
    for row in 0..20 {
        let colour = 31 + row % 6;
        text += &format!("\r\x1b[2K\x1b[{colour}m{tick:08} row {row:02} \x1b[0m");
        text += &"a".repeat(usize::from(COLS) - 30);
        text += "\r\n";
    }
    text += "\x1b[?2026l";
    text.into_bytes()
}

/// A long answer of an agent: 200 lines that scroll.
fn agent_scroll() -> Vec<u8> {
    (0..200)
        .flat_map(|line| format!("{line:05} {}\r\n", "s".repeat(100)).into_bytes())
        .collect()
}

/// The echo delay of a typed shell while 29 agents print, each shown in an acking pane: p50 and
/// p95 in ms.
pub fn echo_while_agents_print() -> (f64, f64) {
    let (service, sinks) = setup();
    let mut panes = Vec::new();
    for index in 1..=AGENTS {
        let acking = Arc::new(Acking::default());
        let client: ClientRef = acking.clone();
        let terminal = format!("agent-{index}");
        let options = AttachOptions::default();
        let detach = service
            .attach(TASK, Arc::clone(&client), size(), &terminal, options)
            .unwrap();
        panes.push((acking, client, terminal, detach));
    }
    let (heard, arrivals) = channel();
    let typed = Arc::new(Echoes {
        live: AtomicBool::new(false),
        heard: Mutex::new(heard),
    });
    let client: ClientRef = typed.clone();
    let _detach = service
        .attach(TASK, client, size(), "typed", AttachOptions::default())
        .unwrap();
    let all: Vec<Sink> = sinks.lock().unwrap().clone();
    let stop = Arc::new(AtomicBool::new(false));
    let scroll = agent_scroll();
    let agents: Vec<_> = panes
        .iter()
        .enumerate()
        .map(|(index, (acking, client, terminal, _))| {
            let (sink, stop) = (Arc::clone(&all[index]), Arc::clone(&stop));
            let (scroll, service) = (scroll.clone(), service.clone());
            let (acking, client) = (Arc::clone(acking), Arc::clone(client));
            let terminal = terminal.clone();
            // Agents do not redraw in step: each starts at its own point of the 100 ms.
            let offset = index as u64 * AGENT_FRAME_MS / AGENTS as u64;
            let start = Instant::now() + Duration::from_millis(offset);
            std::thread::spawn(move || {
                let mut tick = 0;
                while !stop.load(Ordering::SeqCst) {
                    let due = start + Duration::from_millis(tick * AGENT_FRAME_MS);
                    std::thread::sleep(due.saturating_duration_since(Instant::now()));
                    emit(&sink, &agent_frame(tick));
                    if tick % AGENT_SCROLL_EVERY == AGENT_SCROLL_EVERY - 1 {
                        emit(&sink, &scroll);
                    }
                    let owed = acking.0.lock().unwrap().due.take();
                    if let Some(offset) = owed {
                        service.ack(TASK, &terminal, &client, offset);
                    }
                    tick += 1;
                }
            })
        })
        .collect();
    let measured = echoes(&service, "typed", &all[AGENTS], &arrivals);
    stop.store(true, Ordering::SeqCst);
    for agent in agents {
        agent.join().unwrap();
    }
    drop(panes);
    service.close_all();
    measured
}

/// Counts the bytes that reach the client once the catch-up ended, with the time of each chunk.
struct SplitEchoes {
    live: AtomicBool,
    heard: Mutex<Sender<(Instant, usize)>>,
}

impl TerminalClient for SplitEchoes {
    fn send(&self, frame: Frame) {
        match frame {
            Frame::Message(ServerMessage::Replayed { .. }) => {
                self.live.store(true, Ordering::SeqCst);
            }
            Frame::Bytes(bytes) if self.live.load(Ordering::SeqCst) => {
                self.heard
                    .lock()
                    .unwrap()
                    .send((Instant::now(), bytes.len()))
                    .ok();
            }
            _ => {}
        }
    }
}

/// A shell that answers a key in two writes 1 ms apart while 5 others flood: p95 in ms from the
/// input to the chunk that brings the second byte (the daemon may join the two writes).
pub fn echo_split_while_flooding() -> f64 {
    let (service, sinks) = setup();
    for index in 1..=FLOODING {
        super::open(&service, &format!("flood-{index}"));
    }
    let (heard, arrivals) = channel();
    let split = Arc::new(SplitEchoes {
        live: AtomicBool::new(false),
        heard: Mutex::new(heard),
    });
    let client: ClientRef = split.clone();
    let _detach = service
        .attach(TASK, client, size(), "split", AttachOptions::default())
        .unwrap();
    let all: Vec<Sink> = sinks.lock().unwrap().clone();
    let stop = Arc::new(AtomicBool::new(false));
    let block: Vec<u8> = (0..600)
        .flat_map(|line| format!("{line:05} {}\r\n", "f".repeat(100)).into_bytes())
        .take(64 * 1024)
        .collect();
    let floods: Vec<_> = all[..FLOODING]
        .iter()
        .map(|sink| {
            let (sink, stop, block) = (Arc::clone(sink), Arc::clone(&stop), block.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    emit(&sink, &block);
                }
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(300));
    while arrivals.try_recv().is_ok() {}
    let typed = &all[FLOODING];
    let mut delays = Vec::with_capacity(ECHOES);
    for _ in 0..ECHOES {
        let start = Instant::now();
        // A real key reaches the shell first; the echo path of the daemon keys on this write.
        service.input(TASK, "split", None, "k");
        emit(typed, b"k");
        std::thread::sleep(Duration::from_millis(1));
        emit(typed, b"j");
        let mut got = 0;
        loop {
            let Ok((at, len)) = arrivals.recv_timeout(Duration::from_secs(1)) else {
                delays.push(1000.0);
                break;
            };
            got += len;
            if got >= 2 {
                delays.push(ms(at.duration_since(start)));
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(15));
        while arrivals.try_recv().is_ok() {}
    }
    stop.store(true, Ordering::SeqCst);
    for flood in floods {
        flood.join().unwrap();
    }
    service.close_all();
    delays.sort_by(f64::total_cmp);
    delays[((delays.len() - 1) as f64 * 0.95).round() as usize]
}
