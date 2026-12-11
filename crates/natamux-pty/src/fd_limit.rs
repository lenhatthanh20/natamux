//! The open file limit of the daemon. Each shell holds its pty, and the default soft limit
//! (256 on macOS) ends far below the hundreds of shells the daemon may run.

/// macOS refuses a soft limit above OPEN_MAX (10,240), also when the hard limit is unlimited.
#[cfg(unix)]
const WANTED: nix::libc::rlim_t = 10_240;

/// The soft limit before the first raise; 0 until then. A shell gets it back, see
/// `restore_soft_limit`.
#[cfg(unix)]
static ORIGINAL_SOFT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Raises the soft `RLIMIT_NOFILE` to min(hard, 10,240); never lowers it. Gives the soft limit
/// after the call, or None when it cannot be read.
#[cfg(unix)]
pub fn raise_fd_limit() -> Option<nix::libc::rlim_t> {
    use nix::libc;
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes one rlimit into `limit`, which lives for the call.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0 {
        return None;
    }
    // rlim_t is u32 on some targets and u64 on others.
    #[allow(clippy::unnecessary_cast)]
    let soft = limit.rlim_cur as u64;
    let _ = ORIGINAL_SOFT.compare_exchange(
        0,
        soft,
        std::sync::atomic::Ordering::Relaxed,
        std::sync::atomic::Ordering::Relaxed,
    );
    let wanted = wanted_soft(limit.rlim_cur, limit.rlim_max);
    if wanted == limit.rlim_cur {
        return Some(limit.rlim_cur);
    }
    let raised = libc::rlimit {
        rlim_cur: wanted,
        rlim_max: limit.rlim_max,
    };
    // SAFETY: setrlimit reads one rlimit from `raised`, which lives for the call.
    if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raised) } != 0 {
        return Some(limit.rlim_cur);
    }
    Some(wanted)
}

/// Sets the soft limit back to what it was before the raise. Runs in the child between fork and
/// exec, so only getrlimit and setrlimit: a shell and its jobs keep the limit they always had.
#[cfg(unix)]
pub fn restore_soft_limit() -> std::io::Result<()> {
    use nix::libc;
    let original = ORIGINAL_SOFT.load(std::sync::atomic::Ordering::Relaxed);
    if original == 0 {
        return Ok(());
    }
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit and setrlimit only read or write one rlimit that lives for the call.
    unsafe {
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        #[allow(clippy::unnecessary_cast)]
        let original = original as libc::rlim_t;
        limit.rlim_cur = original.min(limit.rlim_max);
        if libc::setrlimit(libc::RLIMIT_NOFILE, &limit) != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Windows has no such limit for the handles of a ConPTY.
#[cfg(windows)]
pub fn raise_fd_limit() -> Option<u64> {
    None
}

#[cfg(unix)]
fn wanted_soft(soft: nix::libc::rlim_t, hard: nix::libc::rlim_t) -> nix::libc::rlim_t {
    soft.max(hard.min(WANTED))
}

#[cfg(all(test, unix))]
mod tests {
    use super::wanted_soft;

    #[test]
    fn the_soft_limit_rises_to_the_hard_limit_or_10240_and_never_falls() {
        let unlimited = nix::libc::RLIM_INFINITY;
        assert_eq!(wanted_soft(256, unlimited), 10_240);
        assert_eq!(wanted_soft(256, 4_096), 4_096);
        assert_eq!(wanted_soft(1_024, 1_024), 1_024);
        assert_eq!(wanted_soft(65_536, unlimited), 65_536);
    }
}
