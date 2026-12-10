//! The language table lives in `natamux-syntax`, so the daemon's symbol index shares it (T-0434).

pub use natamux_syntax::languages::*;

#[cfg(test)]
#[path = "languages_golden_tests.rs"]
pub(crate) mod golden_tests;
