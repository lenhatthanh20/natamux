//! What `send_input` sent on this test's thread, in order, and how often focus claimed the
//! shell's size.

use std::cell::{Cell, RefCell};

thread_local! {
    static SENT: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static CLAIMS: Cell<usize> = const { Cell::new(0) };
    static SIZES: RefCell<Vec<(u16, u16)>> = const { RefCell::new(Vec::new()) };
}

pub fn record(text: &str) {
    SENT.with(|sent| sent.borrow_mut().push(text.to_owned()));
}

/// What was sent since the last take.
pub fn take() -> Vec<String> {
    SENT.with(|sent| std::mem::take(&mut *sent.borrow_mut()))
}

pub fn claimed() {
    CLAIMS.with(|claims| claims.set(claims.get() + 1));
}

pub fn sized(size: (u16, u16)) {
    SIZES.with(|sizes| sizes.borrow_mut().push(size));
}

/// The pane sizes told to the shell since the last take.
pub fn sizes() -> Vec<(u16, u16)> {
    SIZES.with(|sizes| std::mem::take(&mut *sizes.borrow_mut()))
}

/// The size claims since the last look.
pub fn claims() -> usize {
    CLAIMS.with(|claims| claims.take())
}
