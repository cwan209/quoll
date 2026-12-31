//! The daemon's clock. Test builds move it forward (`system.clockAdvance`) so a black-box test sees
//! a 15-minute timeout in a second. Timers still fire on real time; whoever needs the moved clock
//! subscribes to [`Clock::advanced`] and re-checks.
//!
//! It never goes back. Which of two things came later is read from their times in a hundred places,
//! and a computer sets its clock back now and then (after sleep, by NTP): what came after then
//! counted as older, so words were not delivered and trees stood still (exploratory 275, 12/31).

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tokio::sync::watch;

#[derive(Debug, Clone)]
pub struct Clock {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    offset_ms: AtomicI64,
    advanced: watch::Sender<i64>,
    fixed_base_ms: Option<i64>,
    steady: Mutex<Steady>,
}

/// Further ahead than this, the computer's clock was plainly wrong before: it is followed at once.
const MOST_AHEAD_MS: i64 = 3_600_000;

/// The computer's time, without its steps back: after one, it runs at three quarters of the speed
/// until the computer's clock has caught up. Standing still would leave no order between two things,
/// and at half speed the waits of 15 s before news is told are felt.
#[derive(Debug, Default)]
struct Steady {
    last_ms: i64,
    /// Since when, and from which time on, it runs slowly.
    slow: Option<(i64, Instant)>,
}

impl Steady {
    fn read(&mut self, wall_ms: i64, timer: Instant) -> i64 {
        let slow = self.slow.get_or_insert((self.last_ms, timer));
        let gone = timer.saturating_duration_since(slow.1).as_millis() * 3 / 4;
        let steady = slow
            .0
            .saturating_add(i64::try_from(gone).unwrap_or(i64::MAX));
        if wall_ms >= steady || steady - wall_ms > MOST_AHEAD_MS {
            self.slow = None;
            self.last_ms = wall_ms;
        } else {
            self.last_ms = steady;
        }
        self.last_ms
    }
}

fn wall_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

impl Default for Clock {
    fn default() -> Self {
        Self::system()
    }
}

impl Clock {
    #[must_use]
    pub fn system() -> Self {
        Self::with_base(None)
    }

    /// A clock frozen at `base_ms` until advanced (unit tests).
    #[must_use]
    pub fn fixed(base_ms: i64) -> Self {
        Self::with_base(Some(base_ms))
    }

    fn with_base(fixed_base_ms: Option<i64>) -> Self {
        let (advanced, _) = watch::channel(0);
        Self {
            inner: Arc::new(Inner {
                offset_ms: AtomicI64::new(0),
                advanced,
                fixed_base_ms,
                steady: Mutex::default(),
            }),
        }
    }

    #[must_use]
    pub fn now_ms(&self) -> i64 {
        let base = self.inner.fixed_base_ms.unwrap_or_else(|| {
            let steady = &self.inner.steady;
            let mut steady = steady.lock().unwrap_or_else(PoisonError::into_inner);
            // Read under the lock: a time read before another thread's would look like a step back.
            steady.read(wall_ms(), Instant::now())
        });
        base.saturating_add(self.inner.offset_ms.load(Ordering::SeqCst))
    }

    /// ISO 8601 UTC with milliseconds, as JS `toISOString()` writes it (events compare as text).
    #[must_use]
    pub fn now_iso(&self) -> String {
        iso_from_ms(self.now_ms())
    }

    /// Goes on from `ms`, the newest time a daemon before this one wrote down.
    pub fn go_on_from(&self, ms: i64) {
        let steady = &self.inner.steady;
        let mut steady = steady.lock().unwrap_or_else(PoisonError::into_inner);
        if ms > steady.last_ms {
            *steady = Steady {
                last_ms: ms,
                slow: None,
            };
        }
    }

    /// `at`, which another program on this computer read from its clock, as this clock tells it.
    #[must_use]
    pub fn as_here(&self, at: &str) -> String {
        let now = self.now_ms();
        let offset = self.inner.offset_ms.load(Ordering::SeqCst);
        let ahead = match self.inner.fixed_base_ms {
            Some(_) => 0,
            None => now - offset - wall_ms(),
        };
        match ms_from_iso(at) {
            // Some ms pass between the two readings above.
            Some(ms) if ahead > 50 => iso_from_ms(ms.saturating_add(ahead).min(now)),
            _ => at.to_owned(),
        }
    }

    /// Test builds only; the caller checks that.
    pub fn advance(&self, ms: i64) {
        let total = self.inner.offset_ms.fetch_add(ms, Ordering::SeqCst) + ms;
        self.inner.advanced.send_replace(total);
    }

    /// Changes each time the clock is advanced.
    #[must_use]
    pub fn advanced(&self) -> watch::Receiver<i64> {
        self.inner.advanced.subscribe()
    }
}

/// Milliseconds since the epoch → `YYYY-MM-DDTHH:MM:SS.mmmZ` (proleptic Gregorian, UTC).
#[must_use]
#[allow(clippy::many_single_char_names)]
pub fn iso_from_ms(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    let (h, m, s, milli) = (
        rem / 3_600_000,
        rem / 60_000 % 60,
        rem / 1000 % 60,
        rem % 1000,
    );
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}.{milli:03}Z")
}

/// `YYYY-MM-DDTHH:MM:SS(.fff)Z` (what [`iso_from_ms`] and JS `toISOString` write) → epoch ms.
#[must_use]
pub fn ms_from_iso(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let num = |from: usize, len: usize| -> Option<i64> {
        let s = text.get(from..from + len)?;
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse().ok())?
    };
    if b.get(4) != Some(&b'-') || b.get(10) != Some(&b'T') || !text.ends_with('Z') {
        return None;
    }
    let (y, mo, d) = (num(0, 4)?, num(5, 2)?, num(8, 2)?);
    let (h, mi, sec) = (num(11, 2)?, num(14, 2)?, num(17, 2)?);
    let milli = match text.get(19..text.len() - 1) {
        Some("") => 0,
        Some(frac) if frac.starts_with('.') && frac.len() >= 2 => {
            let digits = frac.get(1..)?;
            let padded: String = digits.chars().chain("000".chars()).take(3).collect();
            padded.parse::<i64>().ok()?
        }
        _ => return None,
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if mo > 2 { mo - 3 } else { mo + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400_000 + h * 3_600_000 + mi * 60_000 + sec * 1000 + milli)
}

/// "90s", "5m", "1.5h", "200ms" → milliseconds.
#[must_use]
pub fn parse_duration(text: &str) -> Option<i64> {
    let split = text.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let (num, unit) = text.split_at(split);
    let unit_ms = match unit {
        "ms" => 1.0,
        "s" => 1000.0,
        "m" => 60_000.0,
        "h" => 3_600_000.0,
        _ => return None,
    };
    if num.is_empty() || num.starts_with('.') || num.ends_with('.') || num.matches('.').count() > 1
    {
        return None;
    }
    let n: f64 = num.parse().ok()?;
    #[allow(clippy::cast_possible_truncation)]
    Some((n * unit_ms).round() as i64)
}

#[cfg(test)]
mod iso_tests {
    use super::*;

    #[test]
    fn iso_round_trips() {
        for ms in [0, 1, 951_782_400_000, 1_797_552_000_123, 4_102_444_799_999] {
            assert_eq!(ms_from_iso(&iso_from_ms(ms)), Some(ms), "{ms}");
        }
        assert_eq!(
            ms_from_iso("2026-12-18T09:00:00Z"),
            ms_from_iso("2026-12-18T09:00:00.000Z")
        );
        assert_eq!(ms_from_iso("2026-12-18 09:00:00Z"), None);
        assert_eq!(ms_from_iso("garbage"), None);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_step_back_of_the_computers_clock_is_not_followed() {
        let (mut s, t) = (Steady::default(), Instant::now());
        let after = |ms| t + Duration::from_millis(ms);
        assert_eq!(s.read(100_000, t), 100_000);
        // Set back by 10 s: on from there, more slowly, until the two meet after 40 s.
        assert_eq!(s.read(90_000, t), 100_000);
        assert_eq!(s.read(91_000, after(1000)), 100_750);
        assert_eq!(s.read(129_000, after(39_000)), 129_250);
        assert_eq!(s.read(131_000, after(41_000)), 131_000);
        // Read often, it still goes on.
        assert_eq!(s.read(121_000, after(41_000)), 131_000);
        for ms in 1..=20 {
            s.read(121_000, after(41_000 + ms));
        }
        assert_eq!(s.read(121_000, after(41_020)), 131_015);
    }

    #[test]
    fn a_clock_that_was_hours_ahead_is_set_right_at_once() {
        let (mut s, t) = (Steady::default(), Instant::now());
        s.read(2 * MOST_AHEAD_MS, t);
        assert_eq!(s.read(1000, t), 1000);
        assert_eq!(s.read(1001, t), 1001);
    }

    #[test]
    fn goes_on_from_what_an_earlier_daemon_wrote() {
        let c = Clock::system();
        let ahead = wall_ms() + 60_000;
        c.go_on_from(ahead);
        assert!((ahead..ahead + 5000).contains(&c.now_ms()));
        c.go_on_from(ahead - 1000);
        assert!(c.now_ms() >= ahead);
        // A hook that ran just now, by the computer's clock.
        let here = ms_from_iso(&c.as_here(&iso_from_ms(wall_ms()))).unwrap();
        assert!((ahead - 1000..ahead + 5000).contains(&here));
        let c = Clock::system();
        assert_eq!(c.as_here("2026-12-18T09:00:00Z"), "2026-12-18T09:00:00Z");
    }

    #[test]
    fn iso_matches_js() {
        assert_eq!(iso_from_ms(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_from_ms(1_797_580_800_123), "2026-12-18T08:00:00.123Z");
        assert_eq!(iso_from_ms(951_782_400_000), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn advance_moves_now_and_notifies() {
        let c = Clock::fixed(1000);
        let mut rx = c.advanced();
        c.advance(500);
        assert_eq!(c.now_ms(), 1500);
        assert!(rx.has_changed().unwrap());
        assert_eq!(*rx.borrow_and_update(), 500);
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("90s"), Some(90_000));
        assert_eq!(parse_duration("1.5h"), Some(5_400_000));
        assert_eq!(parse_duration("200ms"), Some(200));
        assert_eq!(parse_duration("5"), None);
        assert_eq!(parse_duration("m"), None);
        assert_eq!(parse_duration("1.2.3s"), None);
    }
}
