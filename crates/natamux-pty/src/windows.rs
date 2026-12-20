//! The Windows pseudo terminal: ConPTY through `alacritty_terminal`. One thread owns it, reads its
//! output, writes the input and resizes it, and tells when the shell ended.

use std::collections::HashMap;
use std::io::{self, ErrorKind, Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use alacritty_terminal::event::{OnResize, WindowSize};
use alacritty_terminal::tty::{self, ChildEvent, EventedPty, EventedReadWrite, Options, Shell};

use crate::da1::{DA1_ANSWER, Da1Filter};
use crate::process_table::{ProcessTable, TableReader};
use crate::pty::{Pty, PtyEvents, Signal, SpawnOptions};
use crate::queued_input::{Input, take_queued};
use crate::shell_command::shell_command;
use crate::table_flight::shared_table;

/// The ConPTY output pipe does not block, and waiting on it needs a poller. A short sleep when it
/// is empty keeps one shell cheap. shortcut: up to IDLE_POLL of extra delay on the first output
/// after a quiet moment; use alacritty's poller if typing feels slow on Windows.
const BUSY_POLL: Duration = Duration::from_millis(1);
const IDLE_POLL: Duration = Duration::from_millis(5);
/// No console window flashes up for the table read.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Prints the process table in the `ps -o pid=,ppid=,stat=,args=` format of `ProcessTable::parse`.
const TABLE_SCRIPT: &str = concat!(
    "[Console]::OutputEncoding=[Text.Encoding]::UTF8; ",
    "Get-CimInstance Win32_Process | ForEach-Object { '{0} {1} S {2}' -f ",
    "$_.ProcessId,$_.ParentProcessId,",
    r"($(if ($_.CommandLine) {$_.CommandLine} else {$_.Name}) -replace '[\r\n]',' ') }",
);

pub fn spawn(options: SpawnOptions) -> io::Result<Box<dyn Pty>> {
    if options.isolation.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            crate::sandbox_plan::UNSUPPORTED,
        ));
    }
    let (program, args) = shell_command(&options.env, true, &|_| false);
    let config = Options {
        shell: Some(Shell::new(program, args)),
        working_directory: Some(options.cwd.clone()),
        drain_on_exit: true,
        env: options.env.clone().into_iter().collect::<HashMap<_, _>>(),
        escape_args: true,
    };
    let mut pty = tty::new(&config, size(options.cols, options.rows), 0)?;
    let pid = pty.child_watcher().pid().map(|pid| pid.get());
    let (input, inputs) = mpsc::channel();
    Ok(Box::new(WindowsPty {
        pty: Some((pty, inputs)),
        input,
        pid,
        paused: Arc::new(AtomicBool::new(false)),
    }))
}

fn size(cols: u16, rows: u16) -> WindowSize {
    WindowSize {
        num_lines: rows,
        num_cols: cols,
        cell_width: 1,
        cell_height: 1,
    }
}

struct WindowsPty {
    pty: Option<(tty::Pty, Receiver<Input>)>,
    input: Sender<Input>,
    pid: Option<u32>,
    paused: Arc<AtomicBool>,
}

impl Pty for WindowsPty {
    fn start(&mut self, events: PtyEvents) {
        let Some((pty, inputs)) = self.pty.take() else {
            return;
        };
        let paused = Arc::clone(&self.paused);
        thread::spawn(move || run(pty, inputs, events, &paused));
    }

    fn write(&mut self, data: &[u8]) {
        let _ = self.input.send(Input::Write(data.to_vec()));
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        let _ = self.input.send(Input::Resize(cols, rows));
    }

    fn pause(&mut self) {
        self.paused.store(true, Ordering::SeqCst);
    }

    fn resume(&mut self) {
        self.paused.store(false, Ordering::SeqCst);
    }

    // Windows has no signals; the shell and what runs in it are ended outright.
    fn kill(&mut self, _signal: Signal) {
        if let Some(pid) = self.pid {
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    /// A fresh table: a one-off caller wants what runs now. The daemon shares one through
    /// `processes`.
    fn commands(&self) -> Option<Vec<String>> {
        self.commands_in(&read_processes(true))
    }

    fn commands_in(&self, table: &ProcessTable) -> Option<Vec<String>> {
        let pid = i32::try_from(self.pid?).ok()?;
        Some(table.commands_under(pid))
    }

    /// Only the agent lookups read a table here. A kill is `taskkill /T` and needs none, so a
    /// fresh read (a close) gets an empty table at once instead of waiting for PowerShell.
    fn processes(&self) -> Option<TableReader> {
        Some(Arc::new(|fresh| {
            if fresh {
                Arc::new(ProcessTable::default())
            } else {
                read_processes(false)
            }
        }))
    }
}

fn read_processes(fresh: bool) -> Arc<ProcessTable> {
    shared_table(fresh, read_table)
}

/// A failed read gives an empty table: no agent is found, nothing breaks.
fn read_table() -> ProcessTable {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", TABLE_SCRIPT])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match out {
        Ok(out) if out.status.success() => {
            ProcessTable::parse(&String::from_utf8_lossy(&out.stdout))
        }
        _ => ProcessTable::default(),
    }
}

fn run(mut pty: tty::Pty, inputs: Receiver<Input>, events: PtyEvents, paused: &AtomicBool) {
    let PtyEvents {
        mut on_data,
        on_exit,
    } = events;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut pending: Vec<u8> = Vec::new();
    let mut da1 = Da1Filter::default();
    let mut exited: Option<Option<i32>> = None;
    loop {
        let mut busy = false;
        if let Some((cols, rows)) = take_queued(&inputs, &mut pending) {
            pty.on_resize(size(cols, rows));
        }
        while !pending.is_empty() {
            match pty.writer().write(&pending) {
                Ok(0) => break,
                Ok(written) => {
                    pending.drain(..written);
                    busy = true;
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => break,
                Err(_) => {
                    pending.clear();
                }
            }
        }
        while !paused.load(Ordering::SeqCst) {
            match pty.reader().read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    let (data, answer) = da1.feed(&buffer[..read]);
                    if answer {
                        pending.extend_from_slice(DA1_ANSWER);
                    }
                    if !data.is_empty() {
                        on_data(data);
                    }
                    busy = true;
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if exited.is_none() {
            if let Some(ChildEvent::Exited(status)) = pty.next_child_event() {
                exited = Some(status.and_then(|status| status.code()));
                // One more pass reads what the shell printed last.
                continue;
            }
        } else if !busy {
            break;
        }
        thread::sleep(if busy { BUSY_POLL } else { IDLE_POLL });
    }
    let held = da1.flush();
    if !held.is_empty() {
        on_data(held);
    }
    on_exit(exited.flatten());
}
