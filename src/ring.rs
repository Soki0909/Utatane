//! The one copy of a session's output. Readers hold a position, not a buffer,
//! so a slow phone costs nothing: it skips ahead instead of queueing.
use std::collections::VecDeque;

pub struct Ring {
    buf: VecDeque<u8>,
    cap: usize,
    end: u64,
    trimmed: bool,
}

pub enum Read {
    /// Contiguous bytes following the caller's position.
    Next(Vec<u8>, u64),
    /// The caller's position is gone; redraw from this snapshot.
    Reset(Vec<u8>, u64),
}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Self { buf: VecDeque::new(), cap, end: 0, trimmed: false }
    }

    pub fn end(&self) -> u64 {
        self.end
    }

    pub fn push(&mut self, data: &[u8]) {
        self.end += data.len() as u64;
        let skip = data.len().saturating_sub(self.cap);
        let data = &data[skip..];
        let over = (self.buf.len() + data.len()).saturating_sub(self.cap);
        self.trimmed |= skip != 0 || over != 0;
        self.buf.drain(..over);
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
                Read::Reset(self.buf.range(skip..).copied().collect(), self.end)
            }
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

}
