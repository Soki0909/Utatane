//! Picks the operating-system commands (`ESC ] … BEL`) out of terminal output:
//! titles, and the state agy reports. They may be split over any two reads.

/// Longer ones are pictures or clipboards, never ours.
const MAX: usize = 4096;

#[derive(Default)]
pub struct Osc {
    body: Vec<u8>,
    at: At,
}

#[derive(Default, PartialEq)]
enum At {
    #[default]
    Text,
    Esc,
    Body,
    BodyEsc,
}

impl Osc {
    pub fn feed(&mut self, mut d: &[u8], mut found: impl FnMut(&[u8])) {
        while !d.is_empty() {
            if self.at == At::Text {
                let Some(i) = d.iter().position(|b| *b == 0x1b) else { return };
                d = &d[i + 1..];
                self.at = At::Esc;
                continue;
            }
            let b = d[0];
            d = &d[1..];
            self.at = match (&self.at, b) {
                (At::Esc, b']') => {
                    self.body.clear();
                    At::Body
                }
                (At::Body, 7) | (At::BodyEsc, b'\\') => {
                    if self.body.len() < MAX {
                        found(&self.body);
                    }
                    At::Text
                }
                (At::Body, 0x1b) => At::BodyEsc,
                (At::Body, _) => {
                    if self.body.len() < MAX {
                        self.body.push(b);
                    }
                    At::Body
                }
                (_, 0x1b) => At::Esc,
                _ => At::Text,
            };
        }
    }
}

/// The title a CLI set, without the mark it animates in front of it.
pub fn title(body: &[u8]) -> Option<String> {
    let t = std::str::from_utf8(body.strip_prefix(b"0;").or(body.strip_prefix(b"2;"))?).ok()?.trim();
    let t = match t.split_once(' ') {
        Some((mark, rest)) if mark.chars().count() == 1 && !mark.starts_with(char::is_alphanumeric) => rest.trim(),
        _ => t,
    };
    (!t.is_empty()).then(|| t.chars().take(80).collect())
}

/// Whether the mark in front of Claude's title is the one that turns while it works.
/// It stands still at rest, and as long as a question is on the screen.
pub fn turns(body: &[u8]) -> bool {
    let mark = |b: &[u8]| std::str::from_utf8(b.strip_prefix(b"0;").or(b.strip_prefix(b"2;"))?).ok()?.split_once(' ')?.0.chars().next();
    mark(body).is_some_and(|c| matches!(c, '◐'..='◓' | '\u{2800}'..='\u{28ff}'))
}

/// `7501;state=<s>[:kind=<k>]:app=<a>[:title=<base64>][:msg=<base64>]`
pub fn field(body: &[u8], name: &str) -> Option<String> {
    let s = std::str::from_utf8(body.strip_prefix(b"7501;")?).ok()?;
    s.split(':').find_map(|p| p.strip_prefix(name)?.strip_prefix('=')).map(str::to_string)
}

pub fn text(body: &[u8], name: &str) -> Option<String> {
    String::from_utf8(crate::push::unbase64(&field(body, name)?)?).ok()
}

/// The letters on a screen, without spaces, which a repaint may skip over.
pub fn plain(b: &[u8]) -> String {
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        match (b[i], b.get(i + 1)) {
            (0x1b, Some(b'[')) => {
                i += 2;
                while i < b.len() && !(0x40..=0x7e).contains(&b[i]) {
                    i += 1;
                }
            }
            (0x1b, Some(b']')) => {
                while i < b.len() && b[i] != 7 && !(b[i] == 0x1b && b.get(i + 1) == Some(&b'\\')) {
                    i += 1;
                }
            }
            (0x1b, _) => i += 1,
            (c, _) if c > b' ' => out.push(c),
            _ => {}
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether output holds more than the marks around an update (`ESC [ ? 2026 h` and `l`).
/// `at`: how much of a mark the output before it ended in.
pub fn shows(d: &[u8], at: &mut u8) -> bool {
    const MARK: &[u8] = b"\x1b[?2026";
    for &b in d {
        if !MARK.get(*at as usize).map_or(matches!(b, b'h' | b'l'), |m| *m == b) {
            *at = 0;
            return true;
        }
        *at = (*at + 1) % (MARK.len() as u8 + 1);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_update_shows_nothing() {
        const EMPTY: &[u8] = b"\x1b[?2026h\x1b[?2026l";
        for cut in 0..=EMPTY.len() {
            let mut at = 0;
            for _ in 0..3 {
                assert!(!shows(&EMPTY[..cut], &mut at) && !shows(&EMPTY[cut..], &mut at), "{cut}");
            }
        }
        assert!(!shows(&EMPTY.repeat(3), &mut 0));
        for d in [&b"a"[..], b"\x1b[?2026hx\x1b[?2026l", b"\x1b[?2026h\x1b[2K\x1b[?2026l", b"\x1b[?2025h", b"\x1b[?2026x"] {
            assert!(shows(d, &mut 0), "{d:?}");
        }
        // One that began as a mark and went on otherwise.
        let mut at = 0;
        assert!(!shows(b"\x1b[?20", &mut at) && shows(b"04h", &mut at) && !shows(EMPTY, &mut at));
    }

    #[test]
    fn a_turning_mark_means_work() {
        assert!(turns("0;◐ Fix it".as_bytes()) && turns("2;⠂ Fix it".as_bytes()));
        assert!(!turns("0;✳ Fix it".as_bytes()) && !turns(b"0;Claude Code") && !turns(b"7501;x y"));
    }

    #[test]
    fn finds_commands_however_they_are_split() {
        let s = b"a\x1b]0;\xe2\x9c\xb3 Fix it\x07b\x1b[1m\x1b\x1b]7501;state=blocked:kind=permission:msg=aGk=\x1b\\c\x1b]2;x\x1bz\x1b]2;y\x07";
        for n in 1..s.len() {
            let (mut o, mut v) = (Osc::default(), vec![]);
            for c in s.chunks(n) {
                o.feed(c, |b| v.push(b.to_vec()));
            }
            assert_eq!(v.len(), 3, "{n}");
            assert_eq!(title(&v[0]).as_deref(), Some("Fix it"));
            assert_eq!(field(&v[1], "state").as_deref(), Some("blocked"));
            assert_eq!(text(&v[1], "msg").as_deref(), Some("hi"));
            assert_eq!(title(&v[2]).as_deref(), Some("y"));
        }
    }

    #[test]
    fn an_endless_one_is_dropped() {
        let (mut o, mut n) = (Osc::default(), 0);
        o.feed(b"\x1b]52;", |_| n += 1);
        o.feed(&vec![b'x'; 1 << 20], |_| n += 1);
        assert!(o.body.capacity() <= 2 * MAX);
        o.feed(b"\x07\x1b]0;t\x07", |_| n += 1);
        assert_eq!(n, 1);
    }
}
