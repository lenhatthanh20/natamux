//! An upper bound on the rows a piece of output can push into the history. The screen parses
//! output in pieces under a budget, so it moves the oldest rows out of alacritty before alacritty
//! drops them (T-0438 C-T1).

/// The longest escape sequence kept back for the next write when a write ends inside it.
const MAX_HELD: usize = 256;

#[derive(Default)]
pub(crate) struct ScrollBound {
    /// The start of an escape sequence at the end of the last write.
    held: Vec<u8>,
    /// A sequence too long to hold ended a write: its end may scroll the whole screen.
    cut_escape: bool,
}

/// The first part of some output, to parse at once.
pub(crate) struct Piece {
    pub(crate) len: usize,
    /// The most rows it can push into the history. Over the budget only when its first token is.
    pub(crate) rows: usize,
    /// It ends with a sequence that can clear the history.
    pub(crate) clears: bool,
    /// What comes after it is the start of an escape sequence, for the next write.
    pub(crate) holds_rest: bool,
}

impl ScrollBound {
    pub(crate) fn take_held(&mut self) -> Option<Vec<u8>> {
        (!self.held.is_empty()).then(|| std::mem::take(&mut self.held))
    }

    pub(crate) fn hold(&mut self, rest: &[u8]) {
        self.held.extend_from_slice(rest);
    }

    /// The first piece of `data` that pushes at most `budget` rows into the history of a screen
    /// of `columns` x `lines`. It holds one token at least, unless `data` starts with an escape
    /// sequence to hold. It ends before a switch of the screen buffer, so the normal buffer
    /// can only grow while it is in front, and right after a sequence that can clear.
    pub(crate) fn piece(
        &mut self,
        data: &[u8],
        budget: usize,
        columns: usize,
        lines: usize,
    ) -> Piece {
        // The cursor may stand at the last column, so the first character may wrap.
        let cut = std::mem::take(&mut self.cut_escape);
        let mut rows = 1 + if cut { lines } else { 0 };
        let mut run = 0;
        let mut at = 0;
        while at < data.len() {
            let token = match data[at] {
                b'\n' | 0x0b | 0x0c => Token::plain(1, 1),
                b'\r' => {
                    run = 0;
                    Token::plain(1, 0)
                }
                // A tab or an escape sequence leaves the column unknown: one wrap is counted
                // ahead, and the wraps after it as from column 0.
                b'\t' => {
                    run = 0;
                    Token::plain(1, 1)
                }
                0x1b => match escape(&data[at..], columns, lines) {
                    Some(token) => {
                        run = 0;
                        token
                    }
                    None => {
                        let held = data.len() - at <= MAX_HELD;
                        self.cut_escape = !held;
                        return Piece {
                            len: if held { at } else { data.len() },
                            rows,
                            clears: false,
                            holds_rest: held,
                        };
                    }
                },
                byte if byte < 0x20 => Token::plain(1, 0),
                // A byte takes one cell at most: a wide character has three bytes or more.
                _ => {
                    run += 1;
                    let wraps = run >= columns;
                    if wraps {
                        run = 0;
                    }
                    Token::plain(1, usize::from(wraps))
                }
            };
            if at > 0 && (token.switch || rows + token.rows > budget) {
                break;
            }
            rows += token.rows;
            at += token.len;
            if token.clears {
                return Piece {
                    len: at,
                    rows,
                    clears: true,
                    holds_rest: false,
                };
            }
        }
        Piece {
            len: at,
            rows,
            clears: false,
            holds_rest: false,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Token {
    len: usize,
    rows: usize,
    /// It may switch to or from the alternate screen.
    switch: bool,
    /// It may clear the history.
    clears: bool,
}

impl Token {
    fn plain(len: usize, rows: usize) -> Token {
        Token {
            len,
            rows,
            ..Token::default()
        }
    }
}

/// The escape sequence at the start of `rest`, which starts with ESC. `None` when it goes on
/// in the next write. Its rows count one wrap ahead.
fn escape(rest: &[u8], columns: usize, lines: usize) -> Option<Token> {
    let token = match *rest.get(1)? {
        b'[' => return csi(rest, columns, lines),
        // Index and next line.
        b'D' | b'E' => Token::plain(2, 2),
        // A full reset.
        b'c' => Token {
            len: 2,
            rows: 1,
            clears: true,
            ..Token::default()
        },
        // vte runs a control inside an escape sequence: it is the next token.
        byte if byte < 0x20 => Token::plain(1, 1),
        _ => Token::plain(2, 1),
    };
    Some(token)
}

/// A CSI sequence: scroll up, delete lines and erase the whole display (alacritty pushes the
/// screen into the history for it) can push a screen of rows; a repeat of the last character
/// wraps like that many characters.
fn csi(rest: &[u8], columns: usize, lines: usize) -> Option<Token> {
    let is_param = |byte: &u8| (0x20..=0x3f).contains(byte);
    let end = 2 + rest[2..].iter().position(|byte| !is_param(byte))?;
    let params = &rest[2..end];
    let last = rest[end];
    if !(0x40..=0x7e).contains(&last) {
        // Broken, or a control inside it that vte runs before it goes on: count the worst.
        return Some(Token {
            len: end,
            rows: lines + 1,
            switch: true,
            clears: false,
        });
    }
    let has = |part: &[u8]| params.windows(part.len()).any(|window| window == part);
    let scrolls = match last {
        b'S' | b'M' => lines,
        b'J' if params.contains(&b'2') => lines,
        // From any column, plus the wrap counted ahead.
        b'b' => first_param(params) / columns.max(1) + 1,
        _ => 0,
    };
    Some(Token {
        len: end + 1,
        rows: 1 + scrolls,
        switch: params.first() == Some(&b'?')
            && matches!(last, b'h' | b'l')
            && (has(b"47") || has(b"1049")),
        clears: last == b'J' && params.contains(&b'3'),
    })
}

/// The first parameter, as vte reads it: at most `u16::MAX`.
fn first_param(params: &[u8]) -> usize {
    params
        .iter()
        .take_while(|byte| byte.is_ascii_digit())
        .fold(0, |count: usize, byte| {
            (count * 10 + usize::from(byte - b'0')).min(usize::from(u16::MAX))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(data: &[u8], budget: usize) -> Vec<usize> {
        let mut bound = ScrollBound::default();
        let mut lens = Vec::new();
        let mut rest = data;
        while !rest.is_empty() {
            let piece = bound.piece(rest, budget, 10, 4);
            lens.push(piece.len);
            if piece.holds_rest {
                break;
            }
            rest = &rest[piece.len..];
        }
        lens
    }

    #[test]
    fn a_piece_stays_under_the_budget() {
        // One row ahead for the start, one per line end.
        assert_eq!(split(b"a\nb\nc\nd\n", 3), [5, 3]);
        // The wrap counted ahead, then one per ten bytes: a row of ten columns.
        assert_eq!(split(&[b'x'; 25], 2), [19, 6]);
        assert_eq!(split(b"a\r\nb", 100), [4]);
    }

    #[test]
    fn a_scroll_counts_a_whole_screen() {
        // Start 1, the sequence 1 + 4 lines.
        assert_eq!(split(b"\x1b[5Sa\x1b[2J", 6), [5, 4]);
        // An erase of the end of the screen and colours do not scroll.
        assert_eq!(split(b"\x1b[J\x1b[31ma", 6), [9]);
    }

    #[test]
    fn a_repeat_counts_its_wraps() {
        let mut bound = ScrollBound::default();
        // Start 1, the repeat 1 + 95 / 10 + 1.
        assert_eq!(bound.piece(b"\x1b[95b", 100, 10, 4).rows, 12);
        // Over the budget alone: it starts a piece of its own, and the screen makes room.
        assert_eq!(split(b"a\x1b[95b", 5), [1, 5]);
        assert_eq!(bound.piece(b"\x1b[95b", 5, 10, 4).rows, 12);
        assert_eq!(first_param(b"99999999;2"), usize::from(u16::MAX));
    }

    #[test]
    fn a_piece_ends_before_a_screen_switch_and_after_a_clear() {
        assert_eq!(split(b"ab\x1b[?1049hcd\x1b[?1049l", 100), [2, 10, 8]);
        assert_eq!(split(b"\x1b[?25lab", 100), [8]);
        let mut bound = ScrollBound::default();
        let piece = bound.piece(b"ab\x1b[3Jcd", 100, 10, 4);
        assert_eq!((piece.len, piece.clears), (6, true));
        let piece = bound.piece(b"ab\x1bcd", 100, 10, 4);
        assert_eq!((piece.len, piece.clears), (4, true));
    }

    #[test]
    fn holds_an_escape_sequence_cut_at_the_end() {
        let mut bound = ScrollBound::default();
        let piece = bound.piece(b"ab\x1b[1", 100, 10, 4);
        assert_eq!((piece.len, piece.holds_rest), (2, true));
        bound.hold(b"\x1b[1");
        assert_eq!(bound.take_held(), Some(b"\x1b[1".to_vec()));
        assert_eq!(bound.take_held(), None);
        // Too long to hold: the next piece counts a scroll ahead.
        let mut long = b"\x1b[".to_vec();
        long.extend([b'1'; MAX_HELD]);
        let piece = bound.piece(&long, 100, 10, 4);
        assert_eq!((piece.len, piece.holds_rest), (long.len(), false));
        assert_eq!(bound.piece(b"\na\n", 6, 10, 4).len, 2);
    }
}
