//! The one copy of a session's output. Readers hold a position, not a buffer,
//! so a slow phone costs nothing: it skips ahead instead of queueing.
use std::collections::VecDeque;

pub struct Ring {
    buf: VecDeque<u8>,
    cap: usize,
    end: u64,
    trimmed: bool,
    discarded: TerminalState,
}

pub enum Read {
    /// Contiguous bytes following the caller's position.
    Next(Vec<u8>, u64),
    /// The caller's position is gone; redraw from this snapshot.
    Reset(Vec<u8>, u64),
}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Self { buf: VecDeque::new(), cap, end: 0, trimmed: false, discarded: TerminalState::default() }
    }

    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn push(&mut self, data: &[u8]) {
        self.end += data.len() as u64;
        let skip = data.len().saturating_sub(self.cap);
        let over = (self.buf.len() + data.len().min(self.cap)).saturating_sub(self.cap);
        self.trimmed |= skip != 0 || over != 0;
        self.discarded.scan_front(&self.buf, over);
        self.buf.drain(..over);
        self.discarded.scan(&data[..skip]);
        let data = &data[skip..];
        // Grow in steps up to exactly `cap`; doubling would overshoot it.
        let need = self.buf.len() + data.len();
        if need > self.buf.capacity() {
            let target = (self.buf.capacity() * 2).clamp(need, self.cap);
            self.buf.reserve_exact(target - self.buf.len());
        }
        self.buf.extend(data);
    }

    /// Drop the contents but keep positions moving, so readers see a reset.
    pub fn clear(&mut self) {
        self.buf = VecDeque::new();
        self.end += 1;
        self.trimmed = false;
        self.discarded = TerminalState::default();
    }

    /// `None` means a new reader.
    pub fn read(&self, pos: Option<u64>, max: usize) -> Read {
        let start = self.end - self.buf.len() as u64;
        match pos {
            Some(p) if p >= start && p <= self.end => {
                let from = (p - start) as usize;
                let n = (self.buf.len() - from).min(max);
                Read::Next(self.buf.range(from..from + n).copied().collect(), p + n as u64)
            }
            _ => {
                // A trimmed buffer can begin inside an escape sequence or a UTF-8
                // character; begin at the next line instead.
                let skip = if self.trimmed {
                    self.buf.iter().position(|b| *b == b'\n').map_or(0, |i| i + 1)
                } else { 0 };
                if !self.trimmed {
                    return Read::Reset(self.buf.iter().copied().collect(), self.end);
                }
                let mut state = self.discarded;
                state.scan_front(&self.buf, skip);
                // With no newline, finish a control sequence already cut by the trim.
                let mut skip = skip;
                if skip == 0 {
                    for &byte in &self.buf {
                        if matches!(state.parser, Parser::Ground) || byte == 0x1b {
                            break;
                        }
                        state.scan(std::slice::from_ref(&byte));
                        skip += 1;
                    }
                }
                let prefix = state.active.replay();
                let prefix_len: usize = prefix.clone().map(<[u8]>::len).sum();
                let mut bytes = Vec::with_capacity(prefix_len + self.buf.len() - skip);
                for sequence in prefix {
                    bytes.extend_from_slice(sequence);
                }
                bytes.extend(self.buf.range(skip..).copied());
                Read::Reset(bytes, self.end)
            }
        }
    }
}

// Keep the modes at the beginning of the retained output. Modes changed later
// in the retained output will be applied when the terminal plays it back.
const FLAGS: [(u16, &[u8]); 6] = [
    (1, b"\x1b[?1h"),
    (7, b"\x1b[?7l"),
    (25, b"\x1b[?25l"),
    (1006, b"\x1b[?1006h"),
    (1004, b"\x1b[?1004h"),
    (2004, b"\x1b[?2004h"),
];
const DEFAULT_FLAGS: u8 = 0b110;

#[derive(Clone, Copy, Default)]
struct Modes {
    alt: u16,
    mouse: u16,
    flags: u8,
}

impl Modes {
    fn mark(&mut self, param: u16) {
        match param {
            47 | 1047 | 1049 => self.alt = param,
            1000 | 1002 | 1003 => self.mouse = param,
            _ => {
                if let Some(i) = FLAGS.iter().position(|&(mode, _)| mode == param) {
                    self.flags |= 1 << i;
                }
            }
        }
    }

    fn apply(&mut self, changes: Self, set: bool) {
        if changes.alt != 0 {
            self.alt = if set { changes.alt } else { 0 };
        }
        if changes.mouse != 0 {
            self.mouse = if set { changes.mouse } else { 0 };
        }
        if set {
            self.flags |= changes.flags;
        } else {
            self.flags &= !changes.flags;
        }
    }

    fn replay(self) -> impl Iterator<Item = &'static [u8]> + Clone {
        let alt: Option<&[u8]> = match self.alt {
            47 => Some(b"\x1b[?47h"),
            1047 => Some(b"\x1b[?1047h"),
            1049 => Some(b"\x1b[?1049h"),
            _ => None,
        };
        let mouse: Option<&[u8]> = match self.mouse {
            1000 => Some(b"\x1b[?1000h"),
            1002 => Some(b"\x1b[?1002h"),
            1003 => Some(b"\x1b[?1003h"),
            _ => None,
        };
        let changed = self.flags ^ DEFAULT_FLAGS;
        alt.into_iter().chain(mouse).chain(
            FLAGS.iter().enumerate().filter_map(move |(i, &(_, sequence))| {
                (changed & (1 << i) != 0).then_some(sequence)
            }),
        )
    }
}

#[derive(Clone, Copy)]
enum Parser {
    Ground,
    Escape,
    CsiStart,
    CsiIgnore,
    Private { param: u16, changes: Modes },
    String { osc: bool },
}

#[derive(Clone, Copy)]
struct TerminalState {
    active: Modes,
    parser: Parser,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            active: Modes { flags: DEFAULT_FLAGS, ..Modes::default() },
            parser: Parser::Ground,
        }
    }
}

impl TerminalState {
    fn scan_front(&mut self, buf: &VecDeque<u8>, len: usize) {
        let (first, second) = buf.as_slices();
        let split = len.min(first.len());
        self.scan(&first[..split]);
        self.scan(&second[..len - split]);
    }

    fn scan(&mut self, mut data: &[u8]) {
        use Parser::*;
        while let Some((&byte, rest)) = data.split_first() {
            self.parser = match self.parser {
                Ground => {
                    let Some(esc) = memchr::memchr(0x1b, data) else { return };
                    data = &data[esc + 1..];
                    self.parser = Escape;
                    continue;
                }
                String { osc } => {
                    let end = if osc {
                        memchr::memchr2(0x1b, 7, data)
                    } else {
                        memchr::memchr(0x1b, data)
                    };
                    let Some(end) = end else { return };
                    self.parser = if data[end] == 0x1b { Escape } else { Ground };
                    data = &data[end + 1..];
                    continue;
                }
                _ if byte == 0x1b => Escape,
                _ if matches!(byte, 0x18 | 0x1a) => Ground,
                _ if byte < 0x20 || byte == 0x7f => self.parser,
                Escape => match byte {
                    b'[' => CsiStart,
                    b']' => String { osc: true },
                    b'P' | b'X' | b'^' | b'_' => String { osc: false },
                    b'c' => {
                        self.active = Self::default().active;
                        Ground
                    }
                    _ => Ground,
                },
                CsiStart if byte == b'?' => Private { param: 0, changes: Modes::default() },
                Private { mut param, mut changes } => match byte {
                    b'0'..=b'9' => {
                        param = param.saturating_mul(10).saturating_add(u16::from(byte - b'0'));
                        Private { param, changes }
                    }
                    b';' => {
                        changes.mark(param);
                        Private { param: 0, changes }
                    }
                    b'h' | b'l' => {
                        changes.mark(param);
                        self.active.apply(changes, byte == b'h');
                        Ground
                    }
                    0x40..=0x7e => Ground,
                    _ => CsiIgnore,
                },
                CsiStart | CsiIgnore if (0x40..=0x7e).contains(&byte) => Ground,
                CsiStart | CsiIgnore => CsiIgnore,
            };
            data = rest;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(r: Read) -> (Vec<u8>, u64) {
        match r {
            Read::Next(b, p) => (b, p),
            Read::Reset(..) => panic!("unexpected reset"),
        }
    }

    fn reset(r: Read) -> (Vec<u8>, u64) {
        match r {
            Read::Reset(b, p) => (b, p),
            Read::Next(..) => panic!("expected reset"),
        }
    }

    #[test]
    fn follows_without_loss() {
        let mut r = Ring::new(16);
        r.push(b"abc");
        assert_eq!(reset(r.read(None, 99)), (b"abc".to_vec(), 3));
        r.push(b"defg");
        assert_eq!(next(r.read(Some(3), 2)), (b"de".to_vec(), 5));
        assert_eq!(next(r.read(Some(5), 99)), (b"fg".to_vec(), 7));
    }

    #[test]
    fn slow_reader_resets_at_a_line() {
        let mut r = Ring::new(8);
        r.push(b"111\n222\n333\n");
        assert_eq!(reset(r.read(Some(1), 99)), (b"333\n".to_vec(), 12));
    }

    #[test]
    fn never_exceeds_cap() {
        let mut r = Ring::new(1000);
        for _ in 0..500 {
            r.push(&[b'x'; 37]);
        }
        r.push(&[b'y'; 5000]);
        assert_eq!(r.buf.len(), 1000);
        assert!(r.buf.capacity() <= 1100, "{}", r.buf.capacity());
    }

    #[test]
    fn clear_forces_a_reset() {
        let mut r = Ring::new(8);
        r.push(b"abc");
        r.clear();
        assert_eq!(reset(r.read(Some(3), 99)).0, b"");
    }
    #[test]
    fn a_new_screen_starts_with_its_first_bytes() {
        for b in [b"line".as_slice(), b"first\nsecond\n".as_slice()] {
            let mut r = Ring::new(16);
            r.push(b"old");
            let old = r.end();
            r.clear();
            r.push(b);
            for pos in [None, Some(old)] {
                assert_eq!(reset(r.read(pos, 99)), (b.to_vec(), old + 1 + b.len() as u64));
            }
        }
    }

    #[test]
    fn a_single_push_can_trim_the_first_line() {
        let mut r = Ring::new(10);
        r.push(b"111\n222\n333\n");
        assert_eq!(reset(r.read(None, 99)), (b"222\n333\n".to_vec(), 12));
    }
    #[test]
    fn reset_replays_only_the_modes_before_the_retained_lines() {
        let mut r = Ring::new(25);
        r.push(b"\x1b[?1003;1006;1049;2026h");
        r.push(b"old\n\x1b[?1003l\nnew\n");
        assert_eq!(
            reset(r.read(None, 99)).0,
            b"\x1b[?1049h\x1b[?1003h\x1b[?1006h\x1b[?1003l\nnew\n",
        );
        assert_eq!(next(r.read(Some(r.end() - 4), 99)).0, b"new\n");
    }

    #[test]
    fn a_mode_still_in_history_is_not_prepended() {
        let mut r = Ring::new(16);
        r.push(b"discard me\n\x1b[?1003hnew\n");
        assert_eq!(reset(r.read(None, 99)).0, b"\x1b[?1003hnew\n");
    }

    #[test]
    fn discarded_resets_and_defaults_are_respected() {
        let mut r = Ring::new(8);
        r.push(b"\x1b[?1049;1000;1003;1006h\x1b[?47;1002;1006l\x1b[?7;25lold\nnew\n");
        assert_eq!(reset(r.read(None, 99)).0, b"\x1b[?7l\x1b[?25lnew\n");
        r.push(b"\x1b");
        r.push(b"cold\nnew\n");
        assert_eq!(reset(r.read(None, 99)).0, b"new\n");
    }

    #[test]
    fn a_sequence_can_cross_pushes_and_the_trim_boundary() {
        let mut r = Ring::new(8);
        r.push(b"\x1b[?100");
        r.push(b"3hold\nnew\n");
        assert_eq!(reset(r.read(None, 99)).0, b"\x1b[?1003hnew\n");

        let mut r = Ring::new(5);
        r.push(b"\x1b[?1htext");
        assert_eq!(reset(r.read(None, 99)).0, b"\x1b[?1htext");
    }

    #[test]
    fn a_large_push_remembers_modes_in_its_skipped_prefix() {
        let mut r = Ring::new(8);
        r.push(b"\x1b[?10");
        r.push(b"04;2004hold\nnew\n");
        assert_eq!(reset(r.read(None, 99)).0, b"\x1b[?1004h\x1b[?2004hnew\n");
    }

    #[test]
    fn clear_forgets_discarded_modes_and_partial_sequences() {
        let mut r = Ring::new(8);
        r.push(b"\x1b[?1003h\x1b[?1abcdefgh");
        r.clear();
        r.push(b"hold\nnew\n");
        assert_eq!(reset(r.read(None, 99)).0, b"new\n");
    }

    #[test]
    fn replay_prefix_does_not_change_plain_resume_prompt() {
        let mut r = Ring::new(24);
        r.push(b"\x1b[?1049;1003;1006hold\nResume full session\n");
        let (bytes, _) = reset(r.read(None, 64 << 10));
        assert_eq!(crate::osc::plain(&bytes), "Resumefullsession");
    }

}
