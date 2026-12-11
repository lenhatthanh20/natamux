//! Creates that start together in one repository share one running fetch. There is no time
//! cache: a create that starts after the fetch ended runs its own, so it never reads old data.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};

use natamux_git::exec::GitError;

type Key = (PathBuf, String);

#[derive(Default)]
struct Flight {
    result: Mutex<Option<Result<(), GitError>>>,
    done: Condvar,
    joined: AtomicUsize,
}

type Flights = Mutex<HashMap<Key, Arc<Flight>>>;

static FLIGHTS: OnceLock<Flights> = OnceLock::new();

fn flights() -> &'static Flights {
    FLIGHTS.get_or_init(Mutex::default)
}

/// Runs `work` for `branch` of the repository, or waits for the same call that runs already and
/// gives its result.
pub(crate) fn shared_fetch(
    repo_dir: &Path,
    branch: &str,
    work: impl FnOnce() -> Result<(), GitError>,
) -> Result<(), GitError> {
    let key = (repo_dir.to_path_buf(), branch.to_string());
    let (flight, leader) = {
        let mut map = flights().lock().unwrap_or_else(PoisonError::into_inner);
        match map.get(&key) {
            Some(running) => {
                running.joined.fetch_add(1, Ordering::SeqCst);
                (Arc::clone(running), false)
            }
            None => {
                let flight = Arc::new(Flight::default());
                map.insert(key.clone(), Arc::clone(&flight));
                (flight, true)
            }
        }
    };
    if !leader {
        let mut slot = flight.result.lock().unwrap_or_else(PoisonError::into_inner);
        while slot.is_none() {
            slot = flight
                .done
                .wait(slot)
                .unwrap_or_else(PoisonError::into_inner);
        }
        return slot.clone().unwrap_or(Ok(()));
    }
    let outcome = catch_unwind(AssertUnwindSafe(work))
        .unwrap_or_else(|_| Err(GitError("The fetch stopped before it ended".to_string())));
    // Removed before the result is set, so a create that starts from here runs its own fetch.
    flights()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&key);
    *flight.result.lock().unwrap_or_else(PoisonError::into_inner) = Some(outcome.clone());
    flight.done.notify_all();
    outcome
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::time::Duration;

    use super::*;

    fn joined_of(repo: &Path, branch: &str) -> usize {
        let key = (repo.to_path_buf(), branch.to_string());
        let map = flights().lock().unwrap();
        map.get(&key).map_or(0, |f| f.joined.load(Ordering::SeqCst))
    }

    #[test]
    fn a_second_call_waits_for_the_running_one() {
        let repo = Path::new("/share-test/one");
        let runs = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(AtomicBool::new(false));
        let leader = {
            let (runs, release) = (Arc::clone(&runs), Arc::clone(&release));
            std::thread::spawn(move || {
                shared_fetch(Path::new("/share-test/one"), "main", || {
                    runs.fetch_add(1, Ordering::SeqCst);
                    while !release.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(GitError("origin is away".to_string()))
                })
            })
        };
        while runs.load(Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(2));
        }
        let follower = {
            let runs = Arc::clone(&runs);
            std::thread::spawn(move || {
                shared_fetch(Path::new("/share-test/one"), "main", || {
                    runs.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                })
            })
        };
        while joined_of(repo, "main") == 0 {
            std::thread::sleep(Duration::from_millis(2));
        }
        release.store(true, Ordering::SeqCst);

        let first = leader.join().unwrap();
        let second = follower.join().unwrap();

        assert_eq!(runs.load(Ordering::SeqCst), 1);
        assert_eq!(first, second);
        assert!(first.is_err());
    }

    #[test]
    fn a_call_after_the_fetch_ended_runs_its_own() {
        let repo = Path::new("/share-test/two");
        let runs = AtomicUsize::new(0);
        for _ in 0..2 {
            let ended = shared_fetch(repo, "main", || {
                runs.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
            assert!(ended.is_ok());
        }
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn another_branch_or_repository_runs_its_own() {
        let runs = AtomicUsize::new(0);
        let count = || {
            runs.fetch_add(1, Ordering::SeqCst);
            Ok(())
        };
        assert!(shared_fetch(Path::new("/share-test/three"), "a", count).is_ok());
        assert!(shared_fetch(Path::new("/share-test/three"), "b", count).is_ok());
        assert_eq!(runs.load(Ordering::SeqCst), 2);
    }
}
