//! `terminal-bench.test.ts` for the Rust daemon: the same cases and field names, printed as
//! `TERMINAL_BENCH_JSON`, and flat as `terminal_bench:` for `scripts/perf-check.py`. It runs in
//! the daemon-bench CI job and the daemon job of perf.yml only (`--ignored`, release build), on
//! the real clock.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use natamux_daemon::shared::scheduler::Scheduler;
use natamux_daemon::terminals::service::{AttachOptions, TerminalOptions, TerminalService};
use natamux_daemon::terminals::types::{ClientRef, Frame, Size, TerminalClient};
use natamux_proto::terminals::history::scrollback_lines;
use natamux_proto::terminals::messages::{ACK_EVERY_BYTES, ServerMessage};
use natamux_pty::{Pty, PtyEvents, Signal, SpawnOptions};
use natamux_screen::Screen;
use serde_json::{Value, json};

const HISTORY_LINES: usize = 10_000;
const SCREEN_ROWS: u16 = 40;
const PIECE_CHARS: usize = 64 * 1024;
const PARSE_BYTES: usize = 16 * 1024 * 1024;
const FLOOD_PIECE_CHARS: usize = 4096;
const FLOOD_LINES: usize = 300_000;
const TUI_REDRAWS: usize = 300;
const FLOOD_PIECES_PER_TURN: usize = 8;
const TASK: &str = "T-0001";
const PARSE_RUNS: usize = 5;
/// The rows the phone reads (`SCREEN_ROWS` of `mobile/screen.rs`), and the reads timed.
const PHONE_ROWS: usize = 300;
const PHONE_READS: usize = 100;
/// The small-write row: pieces of a few bytes, as a program that prints with many `write` calls.
const SMALL_PIECE_CHARS: usize = 64;
const SMALL_PARSE_BYTES: usize = 4 * 1024 * 1024;

/// A pty whose output the bench gives.
type Sink = Arc<Mutex<Option<Box<dyn FnMut(Vec<u8>) + Send>>>>;

struct BenchPty(Sink);

impl Pty for BenchPty {
    fn start(&mut self, events: PtyEvents) {
        *self.0.lock().unwrap() = Some(events.on_data);
    }
    fn write(&mut self, _data: &[u8]) {}
    fn resize(&mut self, _cols: u16, _rows: u16) {}
    fn pause(&mut self) {}
    fn resume(&mut self) {}
    fn kill(&mut self, _signal: Signal) {}
}

fn setup() -> (TerminalService, Sink) {
    let sink: Sink = Arc::default();
    let shared = Arc::clone(&sink);
    let spawn = move |_: SpawnOptions| -> std::io::Result<Box<dyn Pty>> {
        Ok(Box::new(BenchPty(Arc::clone(&shared))))
    };
    let service = TerminalService::new(TerminalOptions {
        spawn: Arc::new(spawn),
        workspace_of: Arc::new(|task| Ok(format!("/work/{task}").into())),
        env: [("PATH".to_string(), "/bin".to_string())]
            .into_iter()
            .collect(),
        scheduler: Scheduler::real(),
        on_output: None,
        is_ended: None,
        bus: None,
        on_output_idle: None,
        on_exit: None,
        trace_input: false,
        screens_in: None,
    });
    (service, sink)
}

fn emit(sink: &Sink, text: &str) {
    if let Some(on_data) = sink.lock().unwrap().as_mut() {
        on_data(text.as_bytes().to_vec());
    }
}

#[derive(Default)]
struct Stats {
    frames: u64,
    raw: u64,
    wire: u64,
    first: Option<Instant>,
    last: Option<Instant>,
    tail: String,
}

/// Records the binary frames. Acks as the dashboard does, from another thread, so flow control
/// never puts it behind.
#[derive(Default)]
struct Timed {
    stats: Mutex<Stats>,
    offset: AtomicU64,
    to_ack: AtomicU64,
    live: AtomicBool,
}

impl TerminalClient for Timed {
    fn send(&self, frame: Frame) {
        let bytes = match frame {
            Frame::Message(ServerMessage::Replayed { offset }) => {
                self.offset.store(offset, Ordering::SeqCst);
                self.to_ack.store(offset, Ordering::SeqCst);
                self.live.store(true, Ordering::SeqCst);
                return;
            }
            Frame::Message(_) => return,
            Frame::Bytes(bytes) => bytes,
        };
        if self.live.load(Ordering::SeqCst) {
            let offset =
                self.offset.fetch_add(bytes.len() as u64, Ordering::SeqCst) + bytes.len() as u64;
            if offset - self.to_ack.load(Ordering::SeqCst) >= ACK_EVERY_BYTES {
                self.to_ack.store(offset, Ordering::SeqCst);
            }
        }
        let now = Instant::now();
        let mut stats = self.stats.lock().unwrap();
        stats.first.get_or_insert(now);
        stats.last = Some(now);
        stats.frames += 1;
        stats.raw += bytes.len() as u64;
        let header = match bytes.len() {
            0..=125 => 2,
            126..=65_535 => 4,
            _ => 10,
        };
        stats.wire += bytes.len() as u64 + header;
        let text = format!("{}{}", stats.tail, String::from_utf8_lossy(&bytes));
        stats.tail = text[text.len().saturating_sub(1024)..].to_string();
    }
}

fn plain_line(index: usize, cols: usize) -> String {
    let head = format!("{index:06} ");
    format!(
        "{head}{}\r\n",
        "x".repeat((cols - 1).saturating_sub(head.len()))
    )
}

fn sgr_line(index: usize, cols: usize) -> String {
    let (mut line, mut visible, mut cell) = (String::new(), 0, index);
    while visible < cols - 1 {
        let count = 8.min(cols - 1 - visible);
        line += &format!(
            "\x1b[38;5;{}m\x1b[48;5;{}m{}",
            cell % 256,
            (cell * 7) % 256,
            "y".repeat(count)
        );
        visible += count;
        cell += 1;
    }
    format!("{line}\x1b[0m\r\n")
}

fn line(style: &str, index: usize, cols: usize) -> String {
    if style == "plain" {
        plain_line(index, cols)
    } else {
        sgr_line(index, cols)
    }
}

fn history(cols: usize, style: &str) -> String {
    let total = HISTORY_LINES + usize::from(SCREEN_ROWS);
    let mut text: String = (1..total).map(|index| line(style, index, cols)).collect();
    text += &format!("END-{cols}-{style}\r\n");
    text
}

fn pieces(text: &str, size: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + size).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        out.push(&text[start..end]);
        start = end;
    }
    out
}

fn ms(duration: Duration) -> f64 {
    (duration.as_secs_f64() * 10_000.0).round() / 10.0
}

fn attach(
    service: &TerminalService,
    client: &Arc<Timed>,
    cols: u16,
) -> natamux_daemon::terminals::shells::Detach {
    let client: ClientRef = client.clone();
    let size = Size {
        cols,
        rows: SCREEN_ROWS,
    };
    service
        .attach(TASK, client, size, "1", AttachOptions::default())
        .unwrap()
}

fn snapshot_case(cols: u16, style: &str) -> Value {
    let (service, sink) = setup();
    attach(&service, &Arc::default(), cols).detach();
    for part in pieces(&history(usize::from(cols), style), PIECE_CHARS) {
        emit(&sink, part);
    }
    service.settled(TASK, "1");
    let client: Arc<Timed> = Arc::default();
    let t0 = Instant::now();
    let _detach = attach(&service, &client, cols);
    let held = t0.elapsed();
    let stats = client.stats.lock().unwrap();
    assert!(stats.tail.contains(&format!("END-{cols}-{style}")));
    let at = |instant: Option<Instant>| ms(instant.unwrap().duration_since(t0));
    service.close_all();
    json!({
        "measure": "snapshot", "cols": cols, "style": style,
        "historyRows": scrollback_lines(cols), "snapshotBytes": stats.raw, "wireBytes": stats.wire,
        "frames": stats.frames, "serializeMs": at(stats.first), "attachMs": at(stats.last),
        // The time the shell was held, as no event loop is shared in Rust.
        "maxLoopDelayMs": ms(held),
    })
}

/// One timed parse: the bytes sent, in pieces of `piece` chars, and the seconds until the shell
/// has parsed them all.
fn parse_once(style: &str, piece: usize, target: usize) -> (usize, f64) {
    let (service, sink) = setup();
    attach(&service, &Arc::default(), 120).detach();
    let block: String = (0..200).map(|index| line(style, index, 120)).collect();
    let parts = pieces(&block, piece);
    let mut bytes = 0;
    let t0 = Instant::now();
    while bytes < target {
        for part in &parts {
            emit(&sink, part);
            bytes += part.len();
        }
    }
    service.settled(TASK, "1");
    let seconds = t0.elapsed().as_secs_f64();
    service.close_all();
    (bytes, seconds)
}

/// The median of `PARSE_RUNS` parses: one run is too noisy to read.
fn parse_case(measure: &str, style: &str, piece: usize, target: usize) -> Value {
    let mut runs: Vec<(usize, f64)> = (0..PARSE_RUNS)
        .map(|_| parse_once(style, piece, target))
        .collect();
    runs.sort_by(|a, b| (a.0 as f64 / a.1).total_cmp(&(b.0 as f64 / b.1)));
    let (bytes, seconds) = runs[runs.len() / 2];
    json!({
        "measure": measure, "style": style, "megabytes": (bytes as f64 / 1e5).round() / 10.0,
        "seconds": (seconds * 100.0).round() / 100.0,
        "mbPerSecond": (bytes as f64 / 1e6 / seconds * 10.0).round() / 10.0,
    })
}

/// A width change of a screen with a full history, in ms with 3 decimals: the median of 5.
fn resize_case() -> Value {
    let mut screen = Screen::new(120, SCREEN_ROWS);
    let lines = scrollback_lines(120) + usize::from(SCREEN_ROWS);
    let text: String = (0..lines).map(|index| sgr_line(index, 120)).collect();
    screen.write(text.as_bytes());
    let mut times: Vec<f64> = [100, 140, 100, 140, 120]
        .into_iter()
        .map(|cols| {
            let start = Instant::now();
            screen.resize(cols, SCREEN_ROWS);
            (start.elapsed().as_nanos() as f64 / 1_000.0).round() / 1_000.0
        })
        .collect();
    times.sort_by(f64::total_cmp);
    json!({ "measure": "resize", "resizeMs": times[times.len() / 2] })
}

/// One phone read of a shell with a full SGR history, in ms with 3 decimals: the median of
/// `PHONE_READS`. No `rev`, so each read builds the rows.
fn phone_read_case() -> Value {
    let (service, sink) = setup();
    attach(&service, &Arc::default(), 120).detach();
    for part in pieces(&history(120, "sgr"), PIECE_CHARS) {
        emit(&sink, part);
    }
    service.settled(TASK, "1");
    let mut times: Vec<f64> = (0..PHONE_READS)
        .map(|_| {
            let start = Instant::now();
            let read = service.screen_rows(TASK, "1", PHONE_ROWS, None).unwrap();
            let elapsed = start.elapsed();
            assert_eq!(read.lines.map(|lines| lines.len()), Some(PHONE_ROWS));
            (elapsed.as_nanos() as f64 / 1_000.0).round() / 1_000.0
        })
        .collect();
    service.close_all();
    times.sort_by(f64::total_cmp);
    json!({ "measure": "phone-read", "rows": PHONE_ROWS, "readMs": times[times.len() / 2] })
}

fn live_case(measure: &str, chunks: &[String]) -> Value {
    let (service, sink) = setup();
    let client: Arc<Timed> = Arc::default();
    let _detach = attach(&service, &client, 120);
    let acker = Arc::clone(&client);
    let acking = service.clone();
    let done = Arc::new(AtomicBool::new(false));
    let stop = Arc::clone(&done);
    let client_ref: ClientRef = client.clone();
    let thread = std::thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            acking.ack(TASK, "1", &client_ref, acker.to_ack.load(Ordering::SeqCst));
            std::thread::sleep(Duration::from_micros(200));
        }
    });
    let before = client.stats.lock().unwrap().frames;
    let raw_before = client.stats.lock().unwrap().raw;
    let t0 = Instant::now();
    // As the Node bench, the pty gives FLOOD_PIECES_PER_TURN pieces, then the acks get a turn.
    for (index, chunk) in chunks.iter().enumerate() {
        emit(&sink, chunk);
        if (index + 1) % FLOOD_PIECES_PER_TURN == 0 {
            std::thread::sleep(Duration::from_micros(500));
        }
    }
    std::thread::sleep(Duration::from_millis(50));
    service.settled(TASK, "1");
    done.store(true, Ordering::SeqCst);
    thread.join().unwrap();
    let stats = client.stats.lock().unwrap();
    let frames = stats.frames - before;
    let raw = stats.raw - raw_before;
    let seconds = stats
        .last
        .map_or(1e-6, |last| last.duration_since(t0).as_secs_f64().max(1e-6));
    service.close_all();
    json!({
        "measure": measure, "frames": frames,
        "bytesPerFrame": raw.checked_div(frames).unwrap_or(0),
        "wireOverRaw": ((stats.wire as f64 / stats.raw.max(1) as f64) * 1000.0).round() / 1000.0,
        "framesPerSecond": (frames as f64 / seconds * 10.0).round() / 10.0,
    })
}

/// The numbers of `results` as one flat object, named by case, for `scripts/perf-check.py`.
fn flat(results: &[Value]) -> Value {
    let mut numbers = serde_json::Map::new();
    for result in results {
        let text = |key: &str| result[key].as_str().unwrap_or_default().to_string();
        let measure = text("measure");
        let fields: Vec<(String, &str)> = match measure.as_str() {
            "snapshot" => {
                let case = format!("snapshot_{}_{}", result["cols"], text("style"));
                vec![
                    (format!("{case}_bytes"), "snapshotBytes"),
                    (format!("{case}_serialize_ms"), "serializeMs"),
                ]
            }
            "parse" => vec![(format!("parse_{}_mb_s", text("style")), "mbPerSecond")],
            "parse-small" => vec![("parse_small_writes_mb_s".to_string(), "mbPerSecond")],
            "resize" => vec![("screen_resize_full_history_ms".to_string(), "resizeMs")],
            "phone-read" => vec![("phone_read_ms".to_string(), "readMs")],
            live => {
                // "tui-redraw" is `tui`.
                let case = live.split('-').next().unwrap_or(live);
                vec![
                    (format!("{case}_frames_per_s"), "framesPerSecond"),
                    (format!("{case}_bytes_per_frame"), "bytesPerFrame"),
                    (format!("{case}_wire_over_raw"), "wireOverRaw"),
                ]
            }
        };
        for (name, key) in fields {
            numbers.insert(name, result[key].clone());
        }
    }
    Value::Object(numbers)
}

#[test]
fn the_flat_numbers_name_each_case() {
    let results = [
        json!({
            "measure": "snapshot", "cols": 120, "style": "sgr", "snapshotBytes": 9,
            "serializeMs": 1.5,
        }),
        json!({ "measure": "parse", "style": "plain", "megabytes": 16.8, "mbPerSecond": 80.5 }),
        json!({ "measure": "parse-small", "style": "plain", "mbPerSecond": 12.5 }),
        json!({ "measure": "resize", "resizeMs": 3.25 }),
        json!({ "measure": "phone-read", "rows": 300, "readMs": 0.42 }),
        json!({
            "measure": "flood", "frames": 3, "bytesPerFrame": 4096, "wireOverRaw": 1.001,
            "framesPerSecond": 60.0,
        }),
        json!({
            "measure": "tui-redraw", "frames": 2, "bytesPerFrame": 100, "wireOverRaw": 1.02,
            "framesPerSecond": 30.0,
        }),
    ];
    let numbers = flat(&results);
    let expected = json!({
        "snapshot_120_sgr_bytes": 9, "snapshot_120_sgr_serialize_ms": 1.5,
        "parse_plain_mb_s": 80.5,
        "parse_small_writes_mb_s": 12.5, "screen_resize_full_history_ms": 3.25,
        "phone_read_ms": 0.42,
        "flood_frames_per_s": 60.0, "flood_bytes_per_frame": 4096, "flood_wire_over_raw": 1.001,
        "tui_frames_per_s": 30.0, "tui_bytes_per_frame": 100, "tui_wire_over_raw": 1.02,
    });
    assert_eq!(numbers, expected);
}

#[test]
#[ignore = "a benchmark: the daemon-bench CI job runs it with --release"]
fn terminal_benchmark() {
    let mut results = Vec::new();
    for cols in [80, 120, 200] {
        for style in ["plain", "sgr"] {
            results.push(snapshot_case(cols, style));
        }
    }
    for style in ["plain", "sgr"] {
        results.push(parse_case("parse", style, PIECE_CHARS, PARSE_BYTES));
    }
    results.push(parse_case(
        "parse-small",
        "plain",
        SMALL_PIECE_CHARS,
        SMALL_PARSE_BYTES,
    ));
    results.push(resize_case());
    results.push(phone_read_case());
    let flood: String = (1..=FLOOD_LINES)
        .map(|index| format!("{index}\r\n"))
        .collect();
    let chunks: Vec<String> = pieces(&flood, FLOOD_PIECE_CHARS)
        .into_iter()
        .map(String::from)
        .collect();
    results.push(live_case("flood", &chunks));
    let redraws: Vec<String> = (0..TUI_REDRAWS)
        .map(|step| {
            let rows: Vec<String> = (0..usize::from(SCREEN_ROWS))
                .map(|row| {
                    format!(
                        "\x1b[38;5;{}m{}\x1b[0m",
                        (step + row) % 256,
                        "z".repeat(119)
                    )
                })
                .collect();
            format!("\x1b[?2026h\x1b[H{}\x1b[?2026l", rows.join("\r\n"))
        })
        .collect();
    results.push(live_case("tui-redraw", &redraws));
    println!("terminal_bench: {}", flat(&results));
    println!("TERMINAL_BENCH_JSON {}", Value::Array(results));
}
