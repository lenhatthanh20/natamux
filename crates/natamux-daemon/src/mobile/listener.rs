//! The phone listener: `127.0.0.1:<port>` and nothing else. A change of the settings starts,
//! moves or stops it at once, with no restart of the daemon.

use std::convert::Infallible;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use hyper::StatusCode;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use super::devices::Devices;
use super::pairing::Pairing;
use super::push_sign::Signer;
use super::settings::{self, MobileSettings};
use crate::http::errors::{Answer, error_answer};
use crate::http::server::AppState;
use crate::shared::accept::after_accept_error;

/// The only address the listener binds. There is no option for another one.
pub fn bind_address(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

/// While Strict is on the listener stays down, whatever the settings say.
pub fn strict(state: &AppState) -> bool {
    state.security.state().mode.is_strict()
}

fn conflict(message: &str) -> Box<Answer> {
    Box::new(error_answer(StatusCode::CONFLICT, "conflict", message))
}

struct Bound {
    listener: TcpListener,
    port: u16,
}

async fn bind(port: u16) -> std::io::Result<Bound> {
    let listener = TcpListener::bind(bind_address(port)).await?;
    Ok(Bound { listener, port })
}

/// Starts the accept loop. Called only once the settings that go with it are saved.
fn serve(bound: Bound, state: &Arc<AppState>) -> Running {
    let Bound { listener, port } = bound;
    let (stop, stopped) = watch::channel(false);
    let state = Arc::clone(state);
    let mut accept_stop = stop.subscribe();
    let (done_tx, done) = watch::channel(());
    tokio::spawn(async move {
        loop {
            let accepted = tokio::select! {
                accepted = listener.accept() => accepted,
                _ = accept_stop.changed() => break,
            };
            let (stream, _) = match accepted {
                Ok(accepted) => accepted,
                Err(error) => {
                    // One failed accept must not take the phone listener down.
                    tokio::time::sleep(after_accept_error(&error)).await;
                    continue;
                }
            };
            let state = Arc::clone(&state);
            let mut stopped = stopped.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let state = Arc::clone(&state);
                    async move { Ok::<_, Infallible>(super::routes::handle(request, state).await) }
                });
                let connection =
                    http1::Builder::new().serve_connection(TokioIo::new(stream), service);
                tokio::select! {
                    _ = connection => {}
                    _ = stopped.changed() => {}
                }
            });
        }
        // Close the socket first, then report done: a waiter may bind the port at once.
        drop(listener);
        // Windows frees a listening socket a moment after the drop (a pending accept is
        // cancelled later), so wait until the port refuses connections. Bounded: 2 s.
        let address = bind_address(port);
        for _ in 0..40 {
            if TcpStream::connect(address).await.is_err() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        drop(done_tx);
    });
    Running { port, stop, done }
}

struct Running {
    port: u16,
    stop: watch::Sender<bool>,
    // Reports closed when the accept loop is gone. Clonable, so every stop path can wait on it.
    done: watch::Receiver<()>,
}

impl Running {
    /// Signals the end; the receiver reports closed once the port is free.
    fn end(self) -> watch::Receiver<()> {
        let _ = self.stop.send(true);
        self.done
    }
}

async fn closed(mut done: watch::Receiver<()>) {
    while done.changed().await.is_ok() {}
}

pub struct MobileState {
    pub data_dir: PathBuf,
    pub settings: Mutex<MobileSettings>,
    pub devices: Devices,
    pub pairing: Pairing,
    pub(super) signer: Signer,
    running: Mutex<Option<Running>>,
    // Listeners that were told to end by any path; `shutdown` waits for all of them.
    ending: Mutex<Vec<watch::Receiver<()>>>,
    // One change at a time: two PUTs must not race for the port.
    turn: tokio::sync::Mutex<()>,
}

impl MobileState {
    pub fn open(data_dir: &Path) -> MobileState {
        MobileState {
            data_dir: data_dir.to_path_buf(),
            settings: Mutex::new(settings::load(data_dir)),
            devices: Devices::open(data_dir),
            pairing: Pairing::default(),
            signer: Signer::new(data_dir),
            running: Mutex::default(),
            ending: Mutex::default(),
            turn: tokio::sync::Mutex::new(()),
        }
    }

    pub fn settings(&self) -> MobileSettings {
        self.settings
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The port the listener is on now, None when it is off.
    pub fn running_port(&self) -> Option<u16> {
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.as_ref().map(|running| running.port)
    }

    /// Ends the accept loop and every open connection. `shutdown` waits for the port to be free.
    pub fn stop(&self) {
        // `ending` is locked first and held until the push, so `shutdown` never
        // sees the listener gone from `running` but not yet in `ending`.
        let mut ending = self.ending.lock().unwrap_or_else(PoisonError::into_inner);
        let old = self
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(old) = old {
            ending.retain(|done| done.has_changed().is_ok());
            ending.push(old.end());
        }
    }

    /// Ends the listener and returns once the port is free, also when another path (the request
    /// guard, the watcher) already took it. Waits for a change in progress.
    pub async fn shutdown(&self) {
        let _turn = self.turn.lock().await;
        self.stop();
        let ending =
            std::mem::take(&mut *self.ending.lock().unwrap_or_else(PoisonError::into_inner));
        for done in ending {
            closed(done).await;
        }
    }

    /// Applies the change `change` makes to the current settings: the listener runs exactly when
    /// the result is on and Strict is off, on its port. Read, merge, bind, save and swap happen
    /// under one lock. The new socket is bound before the old listener ends but serves nothing
    /// until the settings are saved, so a failure leaves the old listener and settings as they
    /// were.
    pub async fn apply<F>(&self, state: &Arc<AppState>, change: F) -> Result<(), Box<Answer>>
    where
        F: FnOnce(MobileSettings) -> Result<MobileSettings, Box<Answer>>,
    {
        let _turn = self.turn.lock().await;
        let next = change(self.settings())?;
        let want = next.on && !strict(state);
        // Same port: the running listener stays; hosts are read per request.
        let fresh = if want && self.running_port() != Some(next.port) {
            let port = next.port;
            let bound = bind(port).await;
            Some(bound.map_err(|error| conflict(&format!("Port {port} cannot be used: {error}")))?)
        } else {
            None
        };
        // On failure `fresh` is dropped here, which closes the unused socket.
        settings::save(&self.data_dir, &next).map_err(|error| conflict(&error.to_string()))?;
        *self.settings.lock().unwrap_or_else(PoisonError::into_inner) = next;
        let fresh = fresh.map(|bound| serve(bound, state));
        let old = {
            let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
            match fresh {
                Some(fresh) => running.replace(fresh),
                None if want => None,
                None => running.take(),
            }
        };
        if let Some(old) = old {
            // Report done only when the old socket is released, so an off then on can bind again.
            closed(old.end()).await;
        }
        Ok(())
    }

    /// Ends the listener within a second of every switch to Strict, from any source (the file,
    /// the machine policy, the app). Ends with the daemon.
    pub fn stop_on_strict(&self, state: &Arc<AppState>) {
        let state = Arc::downgrade(state);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
                let Some(state) = state.upgrade() else { return };
                if strict(&state) {
                    state.mobile.stop();
                }
            }
        });
    }

    /// At daemon start: watches for tasks that wait, and runs the listener when the settings say
    /// on. A failure is logged only.
    pub async fn start_saved(&self, state: &Arc<AppState>) {
        super::waits::watch_tasks(state);
        // Under the turn lock, so a PUT during start is either seen here or applied after.
        let _turn = self.turn.lock().await;
        let saved = self.settings();
        if saved.on && !strict(state) {
            match bind(saved.port).await {
                Ok(bound) => {
                    let running = serve(bound, state);
                    *self.running.lock().unwrap_or_else(PoisonError::into_inner) = Some(running);
                }
                Err(error) => {
                    let port = saved.port;
                    eprintln!("The phone listener could not start on port {port}: {error}");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binds_loopback_only() {
        for port in [4318, 1, 65535] {
            let address = bind_address(port);
            assert!(address.ip().is_loopback());
            assert_eq!(address.port(), port);
        }
    }
}
