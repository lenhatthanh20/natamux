//! The input queue of the Windows pseudo terminal. Apart from `windows.rs`, so its test also runs
//! on the other systems.

use std::sync::mpsc::Receiver;

pub(crate) enum Input {
    Write(Vec<u8>),
    Resize(u16, u16),
}

/// Takes every queued input: the writes go to `pending` in order, and the newest size comes back.
/// ConPTY paints its whole view again at each resize, so the sizes before the newest are noise.
pub(crate) fn take_queued(inputs: &Receiver<Input>, pending: &mut Vec<u8>) -> Option<(u16, u16)> {
    let mut size = None;
    while let Ok(input) = inputs.try_recv() {
        match input {
            Input::Write(data) => pending.extend(data),
            Input::Resize(cols, rows) => size = Some((cols, rows)),
        }
    }
    size
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::{Input, take_queued};

    #[test]
    fn a_burst_of_resizes_gives_only_the_newest_size() {
        let (input, inputs) = mpsc::channel();
        for each in [
            Input::Resize(80, 24),
            Input::Write(b"ab".to_vec()),
            Input::Resize(100, 30),
            Input::Write(b"c".to_vec()),
            Input::Resize(120, 40),
        ] {
            input.send(each).unwrap();
        }
        let mut pending = Vec::new();
        assert_eq!(take_queued(&inputs, &mut pending), Some((120, 40)));
        assert_eq!(pending, b"abc");
        assert_eq!(take_queued(&inputs, &mut pending), None);
    }
}
