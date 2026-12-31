//! Repeated reservations follow the PC's civil clock. Only one delivery can be outstanding.
use crate::queue::{self, Queued};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows_sys::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTimeEx, TzSpecificLocalTimeToSystemTimeEx,
};

const DAY: u64 = 86400;
const TICKS: u64 = 10_000_000;
const UNIX: u64 = 116_444_736_000_000_000;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rule { Daily, Weekdays, Weekly }

impl Rule {
    pub fn name(self) -> &'static str {
        match self { Self::Daily => "daily", Self::Weekdays => "weekdays", Self::Weekly => "weekly" }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Repeat {
    pub rule: Rule,
    #[serde(default)]
    pub failures: u8,
    #[serde(default)]
    pub local_at: String,
}

fn windows_time(seconds: u64) -> Option<SYSTEMTIME> {
    let ticks = seconds.checked_mul(TICKS)?.checked_add(UNIX)?;
    let f = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut t = SYSTEMTIME::default();
    (unsafe { FileTimeToSystemTime(&f, &mut t) } != 0).then_some(t)
}

fn seconds(t: &SYSTEMTIME) -> Option<u64> {
    let mut f = FILETIME::default();
    if unsafe { SystemTimeToFileTime(t, &mut f) } == 0 { return None; }
    ((u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime)).checked_sub(UNIX).map(|ticks| ticks / TICKS)
}

/// Represent a local calendar reading as seconds on a clock without DST.
fn local(at: u64) -> Option<u64> {
    let utc = windows_time(at)?;
    let mut time = SYSTEMTIME::default();
    if unsafe { SystemTimeToTzSpecificLocalTimeEx(std::ptr::null(), &utc, &mut time) } == 0 { return None; }
    seconds(&time)
}

fn utc(at: u64) -> Option<u64> {
    let time = windows_time(at)?;
    let mut utc = SYSTEMTIME::default();
    if unsafe { TzSpecificLocalTimeToSystemTimeEx(std::ptr::null(), &time, &mut utc) } == 0 { return None; }
    // A skipped local time must not shift every later occurrence by an hour.
    seconds(&utc).filter(|&t| local(t) == Some(at))
}

fn stamp(at: u64) -> Option<String> {
    let t = windows_time(at)?;
    Some(format!("{:04}-{:02}-{:02}T{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute))
}

fn parse(s: &str) -> Option<u64> {
    let n = |a, b| s.get(a..b)?.parse::<u16>().ok();
    let t = SYSTEMTIME {
        wYear: n(0, 4)?, wMonth: n(5, 7)?, wDay: n(8, 10)?, wHour: n(11, 13)?, wMinute: n(14, 16)?,
        ..SYSTEMTIME::default()
    };
    seconds(&t).filter(|&at| stamp(at).as_deref() == Some(s))
}

/// Find the first real occurrence after the given instant, using the original civil weekday and time.
fn next(rule: Rule, anchor: u64, today: u64, after: u64, to_utc: impl Fn(u64) -> Option<u64>) -> Option<(u64, u64)> {
    let step = if rule == Rule::Weekly { 7 } else { 1 };
    let days = (today / DAY).saturating_sub(anchor / DAY);
    let mut candidate = anchor.checked_add(days / step * step * DAY)?;
    for _ in 0..8 {
        let weekday = (candidate / DAY + 3) % 7; // 1970-01-01 was Thursday, Monday is zero.
        if rule != Rule::Weekdays || weekday < 5 {
            if let Some(at) = to_utc(candidate).filter(|&at| at > after) {
                return Some((at, candidate));
            }
        }
        candidate = candidate.checked_add(step * DAY)?;
    }
    None
}

pub fn start(rule: Rule, time: &str, now: u64) -> Result<(u64, Repeat), String> {
    let invalid = "繰り返す時刻を指定してください";
    let anchor = parse(time).ok_or(invalid)?;
    let today = local(now).ok_or(invalid)?;
    if utc(anchor).map_or(anchor < today / 60 * 60, |at| at < now) {
        return Err("時刻が過去か、先すぎます".into());
    }
    let (at, wall) = next(rule, anchor, today, now.saturating_sub(1), utc).ok_or(invalid)?;
    Ok((at, Repeat { rule, failures: 0, local_at: stamp(wall).ok_or(invalid)? }))
}

fn advance_time(q: &mut Queued, now: u64) -> Option<()> {
    let r = q.repeat.as_mut()?;
    let anchor = parse(&r.local_at).or_else(|| q.at.and_then(local))?;
    let (at, wall) = next(r.rule, anchor, local(now)?, now, utc)?;
    r.local_at = stamp(wall)?;
    q.at = Some(at);
    Some(())
}

pub fn restore(q: &mut Queued, now: u64) -> Result<(), String> {
    let Some(r) = q.repeat.as_mut() else { return Ok(()) };
    if q.at.is_none_or(|at| at <= now) {
        advance_time(q, now).ok_or("次の繰り返し時刻を決められません")?;
    } else if r.local_at.is_empty() {
        r.local_at = q.at.and_then(local).and_then(stamp).unwrap_or_default();
    }
    Ok(())
}

/// Advance the parent and add at most one delivery while the same queue lock is held.
pub fn tick(queue: &mut Vec<Queued>, now: u64, mut number: impl FnMut() -> u32) -> (bool, Vec<(u32, &'static str)>) {
    let due: Vec<_> = queue.iter().filter(|q| q.repeat.is_some() && q.failed.is_none() && q.at.is_some_and(|at| at <= now)).map(|q| q.n).collect();
    let mut changed = false;
    let mut notices = vec![];
    for n in due {
        let mut i = queue.iter().position(|q| q.n == n).unwrap();
        let child = queue.iter().position(|q| q.repeat_of == Some(n));
        let outstanding = child.is_some_and(|i| queue[i].failed.is_none() || queue[i].sending);
        if child.is_none() && queue.len() >= queue::CAPACITY { continue; }
        changed = true;
        let at = queue[i].at;
        if advance_time(&mut queue[i], now).is_none() {
            let reason = "次の繰り返し時刻を決められません";
            queue[i].failed = Some(reason.into());
            notices.push((queue[i].session, reason));
            continue;
        }
        if outstanding { continue; }
        if let Some(child) = child {
            queue.remove(child);
            if child < i { i -= 1; }
            let r = queue[i].repeat.as_mut().unwrap();
            r.failures += 1;
            if r.failures >= 3 {
                let reason = "3 回続けて送れなかったので繰り返しを止めました";
                queue[i].failed = Some(reason.into());
                notices.push((queue[i].session, reason));
                continue;
            }
        }
        let mut delivery = queue[i].clone();
        delivery.n = number();
        delivery.repeat_of = Some(n);
        delivery.repeat = None;
        delivery.at = at;
        queue.push(delivery);
    }
    (changed, notices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_weekends_and_crosses_month_and_year() {
        let at = |s| parse(s).unwrap();
        let first = at("2026-01-30T09:15");
        assert_eq!(next(Rule::Weekdays, first, first, first, Some).unwrap().0, at("2026-02-02T09:15"));
        let saturday = at("2026-01-31T09:15");
        assert_eq!(next(Rule::Weekdays, saturday, saturday, saturday - 1, Some).unwrap().0, at("2026-02-02T09:15"));
        let first = at("2026-12-31T23:55");
        assert_eq!(next(Rule::Daily, first, first, first, Some).unwrap().0, at("2027-01-01T23:55"));
        assert_eq!(next(Rule::Weekly, first, at("2027-01-15T00:00"), at("2027-01-15T00:00"), Some).unwrap().0, at("2027-01-21T23:55"));
    }

    #[test]
    fn keeps_the_civil_minute_across_dst_and_skips_a_missing_time() {
        let at = |s| parse(s).unwrap();
        let first = at("2026-03-07T02:30");
        let gone = at("2026-03-08T02:30");
        let zone = |t| (t != gone).then_some(t + if t < gone { 5 * 3600 } else { 4 * 3600 });
        assert_eq!(next(Rule::Daily, first, first, zone(first).unwrap(), zone).unwrap(), (at("2026-03-09T06:30"), at("2026-03-09T02:30")));
        let first = at("2026-10-31T09:00");
        let fall = at("2026-11-01T02:00");
        let zone = |t| Some(t + if t < fall { 4 * 3600 } else { 5 * 3600 });
        assert_eq!(next(Rule::Daily, first, first, zone(first).unwrap(), zone).unwrap(), (at("2026-11-01T14:00"), at("2026-11-01T09:00")));
    }
}
