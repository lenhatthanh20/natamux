//! A1 (T-0438): the timer, echo, re-attach and CPU rows of the shell scale bench, split from
//! `shells_scale.rs` to keep that file small. They use its helpers for fake shells.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use natamux_daemon::terminals::service::{AttachOptions, TerminalService};
use natamux_daemon::terminals::shells::Detach;
use natamux_daemon::terminals::types::ClientRef;

use super::shells_scale::{
    cpu_seconds, fake_shells, open_nobody, percentile, place, r1, settle_all,
};
use super::{Echoes, FLOODING, Nobody, Sink, echoes, emit, history, ms, setup, size};

/// Small output to each of `sinks` at the pace of a busy agent, until `stop`.
fn trickle(sinks: Vec<Sink>, stop: Arc<AtomicBool>, every: Duration) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let chunk = format!("{}\r\n", "t".repeat(100)).into_bytes();
        while !stop.load(Ordering::SeqCst) {
            let round = Instant::now();
            for (index, sink) in sinks.iter().enumerate() {
                emit(sink, &chunk);
                if index % 15 == 14 {
                    std::thread::sleep(every / (sinks.len() as u32 / 15 + 1));
                }
            }
            std::thread::sleep(every.saturating_sub(round.elapsed()));
        }
    })
}

/// p99 in ms of how late a 5 ms timer fires while `count` shells with a client get output.
pub(super) fn timer_latency(count: usize) -> f64 {
    let (service, sinks) = setup();
    let mut keep: Vec<Detach> = Vec::new();
    for index in 0..count {
        let (task, terminal) = place(index);
        let client: ClientRef = Arc::new(Nobody);
        let options = AttachOptions::default();
        let attached = service.attach(&task, client, size(), &terminal, options);
        keep.push(attached.unwrap());
    }
    let all = sinks.lock().unwrap().clone();
    let stop = Arc::new(AtomicBool::new(false));
    let output = trickle(all, Arc::clone(&stop), Duration::from_millis(20));
    let scheduler = service.scheduler();
    let mut late = Vec::new();
    for _ in 0..400 {
        let (tell, heard) = channel();
        let due = Instant::now() + Duration::from_millis(5);
        scheduler.after(5, move || {
            tell.send(Instant::now()).ok();
        });
        match heard.recv_timeout(Duration::from_secs(1)) {
            Ok(at) => late.push(ms(at.saturating_duration_since(due))),
            Err(_) => late.push(1000.0),
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    stop.store(true, Ordering::SeqCst);
    output.join().unwrap();
    drop(keep);
    service.close_all();
    percentile(&mut late, 0.99)
}

/// CPU percent of the process while `count` shells that nobody watches print a line each 100 ms.
pub(super) fn unwatched_cpu(count: usize) -> f64 {
    let (service, sinks) = fake_shells(count);
    let stop = Arc::new(AtomicBool::new(false));
    let output = trickle(sinks, Arc::clone(&stop), Duration::from_millis(100));
    std::thread::sleep(Duration::from_millis(500));
    let (cpu, start) = (cpu_seconds(), Instant::now());
    std::thread::sleep(Duration::from_secs(5));
    let used = cpu_seconds() - cpu;
    let seconds = start.elapsed().as_secs_f64();
    stop.store(true, Ordering::SeqCst);
    output.join().unwrap();
    service.close_all();
    r1(used / seconds * 100.0)
}

fn start_floods(sinks: &[Sink], stop: &Arc<AtomicBool>) -> Vec<JoinHandle<()>> {
    let block: Vec<u8> = (0..600)
        .flat_map(|line| format!("{line:05} {}\r\n", "f".repeat(100)).into_bytes())
        .take(64 * 1024)
        .collect();
    sinks
        .iter()
        .map(|sink| {
            let (sink, stop, block) = (Arc::clone(sink), Arc::clone(stop), block.clone());
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    emit(&sink, &block);
                }
            })
        })
        .collect()
}

/// A service with a typed shell (index 0, a live client) and `count - 1` more with none.
struct Typed {
    service: TerminalService,
    all: Vec<Sink>,
    // Held: the client leaves when it drops.
    _detach: Detach,
    arrivals: Receiver<Instant>,
}

fn typed_among(count: usize) -> Typed {
    let (service, sinks) = setup();
    let (heard, arrivals) = channel();
    let typed = Arc::new(Echoes {
        live: AtomicBool::new(false),
        heard: Mutex::new(heard),
    });
    let client: ClientRef = typed;
    let (task, terminal) = place(0);
    let detach = service
        .attach(&task, client, size(), &terminal, AttachOptions::default())
        .unwrap();
    for index in 1..count {
        open_nobody(&service, index);
    }
    let all = sinks.lock().unwrap().clone();
    Typed {
        service,
        all,
        _detach: detach,
        arrivals,
    }
}

/// p95 in us of the echo of a typed shell among `count` shells, 5 of them flooding.
pub(super) fn echo_flood(count: usize) -> f64 {
    let typed = typed_among(count.max(FLOODING + 2));
    let (service, all) = (&typed.service, &typed.all);
    let stop = Arc::new(AtomicBool::new(false));
    let floods = start_floods(&all[1..=FLOODING], &stop);
    let (_, p95) = echoes(service, "1", &all[0], &typed.arrivals);
    stop.store(true, Ordering::SeqCst);
    for flood in floods {
        flood.join().unwrap();
    }
    service.close_all();
    p95 * 1000.0
}

/// p95 in us of the echo of a typed shell while 8 shells with a full history get a new client
/// again and again (each attach is a snapshot of the whole history).
pub(super) fn echo_attach_burst() -> f64 {
    let typed = typed_among(9);
    let (service, all) = (&typed.service, &typed.all);
    let text = history();
    for sink in &all[1..] {
        for piece in text.chunks(64 * 1024) {
            emit(sink, piece);
        }
    }
    settle_all(service, 9);
    let stop = Arc::new(AtomicBool::new(false));
    let (flag, again) = (Arc::clone(&stop), service.clone());
    let burst = std::thread::spawn(move || {
        while !flag.load(Ordering::SeqCst) {
            for index in 1..9 {
                let (task, terminal) = place(index);
                let client: ClientRef = Arc::new(Nobody);
                let options = AttachOptions::default();
                // A `Detach` does nothing when dropped: the client must leave by itself.
                if let Ok(attached) = again.attach(&task, client, size(), &terminal, options) {
                    attached.detach();
                }
            }
        }
    });
    let (_, p95) = echoes(service, "1", &all[0], &typed.arrivals);
    stop.store(true, Ordering::SeqCst);
    burst.join().unwrap();
    service.close_all();
    p95 * 1000.0
}

/// Total ms of a new client on each of `count` idle shells with a full history.
pub(super) fn reattach_idle(count: usize) -> f64 {
    let (service, sinks) = fake_shells(count);
    let text = Arc::new(history());
    let printers: Vec<_> = sinks
        .into_iter()
        .map(|sink| {
            let text = Arc::clone(&text);
            std::thread::spawn(move || {
                for piece in text.chunks(64 * 1024) {
                    emit(&sink, piece);
                }
            })
        })
        .collect();
    for printer in printers {
        printer.join().unwrap();
    }
    settle_all(&service, count);
    let start = Instant::now();
    for index in 0..count {
        let (task, terminal) = place(index);
        let client: ClientRef = Arc::new(Nobody);
        drop(service.attach(&task, client, size(), &terminal, AttachOptions::default()));
    }
    let took = ms(start.elapsed());
    service.close_all();
    took
}
