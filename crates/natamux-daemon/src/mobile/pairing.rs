//! The pairing code: 10 characters, one use, 5 minutes, 5 wrong tries.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use subtle::ConstantTimeEq;

/// 32 letters and digits without look-alikes (no I, O, 0, 1).
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
pub const CODE_LENGTH: usize = 10;
pub const VALID_FOR: Duration = Duration::from_secs(300);
const MAX_TRIES: u32 = 5;
const LOCK_FOR: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq)]
pub enum PairError {
    /// A wrong try while a code is active.
    Wrong,
    /// No code is active (none made, used, or ended): nothing to guess, so no audit line.
    Idle,
    /// This try was the last wrong one: closed for a minute.
    Locked,
    /// Tried while closed. The lock was already logged.
    StillLocked,
}

struct Active {
    code: String,
    ends: Instant,
    wrong: u32,
}

#[derive(Default)]
pub struct Pairing {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    active: Option<Active>,
    locked_until: Option<Instant>,
}

fn random_code() -> String {
    let mut bytes = [0u8; CODE_LENGTH];
    if getrandom::fill(&mut bytes).is_err() {
        eprintln!("No random bytes from the system; stopping.");
        std::process::abort();
    }
    // 256 is a multiple of 32, so the choice has no bias.
    bytes
        .iter()
        .map(|byte| char::from(ALPHABET[usize::from(*byte) % 32]))
        .collect()
}

impl Pairing {
    /// A new code voids the old one.
    pub fn new_code(&self) -> (String, Duration) {
        self.new_code_at(Instant::now())
    }

    pub fn new_code_at(&self, now: Instant) -> (String, Duration) {
        let code = random_code();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.active = Some(Active {
            code: code.clone(),
            ends: now + VALID_FOR,
            wrong: 0,
        });
        (code, VALID_FOR)
    }

    pub fn redeem(&self, given: &str) -> Result<(), PairError> {
        self.redeem_at(given, Instant::now())
    }

    pub fn redeem_at(&self, given: &str, now: Instant) -> Result<(), PairError> {
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let state = &mut *guard;
        if state.locked_until.is_some_and(|until| now < until) {
            return Err(PairError::StillLocked);
        }
        state.locked_until = None;
        let Some(active) = state.active.as_mut() else {
            return Err(PairError::Idle);
        };
        if now >= active.ends {
            state.active = None;
            return Err(PairError::Idle);
        }
        let given = given.trim().to_ascii_uppercase();
        if bool::from(given.as_bytes().ct_eq(active.code.as_bytes())) {
            state.active = None;
            return Ok(());
        }
        active.wrong += 1;
        if active.wrong >= MAX_TRIES {
            state.active = None;
            state.locked_until = Some(now + LOCK_FOR);
            return Err(PairError::Locked);
        }
        Err(PairError::Wrong)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_has_ten_plain_characters() {
        let (code, _) = Pairing::default().new_code();
        assert_eq!(code.len(), CODE_LENGTH);
        assert!(code.bytes().all(|byte| ALPHABET.contains(&byte)));
    }

    #[test]
    fn a_try_with_no_active_code_is_idle() {
        let pairing = Pairing::default();
        assert_eq!(pairing.redeem("AAAAAAAAAA"), Err(PairError::Idle));
    }

    #[test]
    fn works_once() {
        let pairing = Pairing::default();
        let (code, _) = pairing.new_code();
        assert_eq!(pairing.redeem(&code.to_lowercase()), Ok(()));
        assert_eq!(pairing.redeem(&code), Err(PairError::Idle));
    }

    #[test]
    fn ends_after_five_minutes() {
        let pairing = Pairing::default();
        let start = Instant::now();
        let (code, _) = pairing.new_code_at(start);
        let late = start + VALID_FOR + Duration::from_secs(1);
        assert_eq!(pairing.redeem_at(&code, late), Err(PairError::Idle));
    }

    #[test]
    fn a_new_code_voids_the_old_one() {
        let pairing = Pairing::default();
        let (old, _) = pairing.new_code();
        let (new, _) = pairing.new_code();
        assert_eq!(pairing.redeem(&old), Err(PairError::Wrong));
        assert_eq!(pairing.redeem(&new), Ok(()));
    }

    #[test]
    fn five_wrong_tries_void_the_code_and_lock_for_a_minute() {
        let pairing = Pairing::default();
        let start = Instant::now();
        let (code, _) = pairing.new_code_at(start);
        for _ in 0..4 {
            assert_eq!(
                pairing.redeem_at("WRONGWRONG", start),
                Err(PairError::Wrong)
            );
        }
        assert_eq!(
            pairing.redeem_at("WRONGWRONG", start),
            Err(PairError::Locked)
        );
        assert_eq!(
            pairing.redeem_at("WRONGWRONG", start),
            Err(PairError::StillLocked)
        );
        assert_eq!(pairing.redeem_at(&code, start), Err(PairError::StillLocked));
        let later = start + Duration::from_secs(61);
        assert_eq!(pairing.redeem_at(&code, later), Err(PairError::Idle));
    }
}
