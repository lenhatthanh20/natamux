//! One read for many callers at once (single flight with generations). Closing 300 shells asks
//! for 300 fresh process tables; each `ps` takes tens of ms, so one after the other they took
//! seconds. Every caller that waits shares the next read instead.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::process_table::ProcessTable;

/// Each agent pane asks for the commands of its shell on a timer, so one read serves them all for
/// a moment.
const PROCESS_TABLE_TTL: Duration = Duration::from_secs(2);

/// The table every shell shares, and when it was read.
static PROCESS_TABLE: Flight<ProcessTable> = Flight::new();

/// One table read at a time, by the platform's `read`: the callers that come meanwhile share the
/// next one. `fresh`: a kill or a leftover check needs the processes of now, from a read that
/// started after it asked.
pub fn shared_table(fresh: bool, read: fn() -> ProcessTable) -> Arc<ProcessTable> {
    PROCESS_TABLE.get(fresh, PROCESS_TABLE_TTL, read)
}

pub struct Flight<T> {
    state: Mutex<State<T>>,
    ended: Condvar,
}

struct State<T> {
    /// Reads started so far, and the number of the newest read that ended. Only one read runs at
    /// a time, so `last` is always the value of read `ended`.
    started: u64,
    ended: u64,
    running: bool,
    last: Option<(Instant, Arc<T>)>,
}

impl<T> Flight<T> {
    pub const fn new() -> Flight<T> {
        Flight {
            state: Mutex::new(State {
                started: 0,
                ended: 0,
                running: false,
                last: None,
            }),
            ended: Condvar::new(),
        }
    }

    /// `fresh`: a value read from a `read` that started after this call (a kill needs the
    /// processes of now). Otherwise a value younger than `ttl`, or the read that runs now.
    pub fn get(&self, fresh: bool, ttl: Duration, read: impl FnOnce() -> T) -> Arc<T> {
        let mut state = self.lock();
        if !fresh
            && let Some((at, value)) = &state.last
            && at.elapsed() < ttl
        {
            return Arc::clone(value);
        }
        // The read that runs now started before this call: a fresh caller waits for the next.
        let wanted = if state.running && !fresh {
            state.started
        } else {
            state.started + 1
        };
        loop {
            if state.ended >= wanted
                && let Some((_, value)) = &state.last
            {
                return Arc::clone(value);
            }
            if !state.running {
                return self.lead(state, read);
            }
            state = self
                .ended
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Runs the read with no lock held and hands its value to every caller that waits for it.
    fn lead(&self, mut state: MutexGuard<'_, State<T>>, read: impl FnOnce() -> T) -> Arc<T> {
        state.started += 1;
        state.running = true;
        let number = state.started;
        drop(state);
        let value = Arc::new(read());
        let mut state = self.lock();
        state.ended = number;
        state.running = false;
        state.last = Some((Instant::now(), Arc::clone(&value)));
        drop(state);
        self.ended.notify_all();
        value
    }

    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Barrier};
    use std::time::{Duration, Instant};

    use super::Flight;

    const TTL: Duration = Duration::from_secs(2);

    /// A slow read that counts itself and gives the time it started.
    fn slow_read(count: &AtomicUsize) -> Instant {
        count.fetch_add(1, Ordering::SeqCst);
        let at = Instant::now();
        std::thread::sleep(Duration::from_millis(50));
        at
    }

    // Regression (T-0438 B-T5): 100 closes at once ran 100 `ps`, one after the other.
    #[test]
    fn a_hundred_fresh_reads_at_once_share_at_most_three_reads() {
        let flight: Flight<Instant> = Flight::new();
        let count = AtomicUsize::new(0);
        let barrier = Barrier::new(100);
        std::thread::scope(|scope| {
            for _ in 0..100 {
                scope.spawn(|| {
                    barrier.wait();
                    let asked = Instant::now();
                    let started = flight.get(true, TTL, || slow_read(&count));
                    // Each caller still sees a read that started after its own request.
                    assert!(*started >= asked);
                });
            }
        });
        let reads = count.load(Ordering::SeqCst);
        assert!((1..=3).contains(&reads), "{reads} reads");
    }

    #[test]
    fn a_fresh_read_never_takes_the_one_that_ran_before_it_asked() {
        let flight: Flight<Instant> = Flight::new();
        let count = AtomicUsize::new(0);
        let first = flight.get(true, TTL, || slow_read(&count));
        let asked = Instant::now();
        let second = flight.get(true, TTL, || slow_read(&count));
        assert!(*second >= asked && second != first);
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_cached_read_takes_a_young_value_or_joins_the_running_read() {
        let flight: Arc<Flight<Instant>> = Arc::new(Flight::new());
        let count = Arc::new(AtomicUsize::new(0));
        std::thread::scope(|scope| {
            let (leader, counter) = (Arc::clone(&flight), Arc::clone(&count));
            let running = scope.spawn(move || leader.get(true, TTL, || slow_read(&counter)));
            while count.load(Ordering::SeqCst) == 0 {
                std::thread::yield_now();
            }
            let joined = flight.get(false, TTL, || slow_read(&count));
            assert_eq!(joined, running.join().unwrap());
        });
        flight.get(false, TTL, || slow_read(&count));
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }
}
