//! Gives memory back to the system after the code index is unloaded. macOS malloc keeps freed
//! pages for later use, so the daemon stayed near its peak (about 230 MB instead of 100 MB)
//! after the switch went off.

/// Returns the free pages of every malloc zone to the system. Does nothing on other systems.
pub fn give_back() {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: a null zone means every zone, a goal of 0 means as much as possible
        // (malloc/malloc.h). The call only frees pages malloc does not use.
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    }
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
}

#[cfg(test)]
mod tests {
    use super::give_back;

    #[test]
    fn give_back_after_many_small_frees_keeps_the_heap_usable() {
        let blocks: Vec<Vec<u8>> = (0..10_000).map(|n| vec![1; 64 + n % 900]).collect();
        drop(blocks);
        give_back();
        let again: Vec<Vec<u8>> = (0..1_000).map(|_| vec![2; 512]).collect();
        assert!(again.iter().all(|block| block[511] == 2));
    }
}
