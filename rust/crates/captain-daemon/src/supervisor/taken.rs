//! Whose keys reach a run's terminal: the person's while they have it, and when they stopped.

use std::time::{Duration, Instant};

use super::{Managed, Supervisor, SupervisorHooks, lock, typed_lines};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Hold {
    #[default]
    Quoll,
    /// The person's, who last touched a key then.
    Person(Instant),
    /// The daemon handed it back, and the person's terminal may still be open: their next key takes
    /// it over again. Without that the key would be lost without a word.
    Lent,
}

impl Hold {
    /// Lends it, unless the person touched a key within `quiet`.
    fn lend(&mut self, quiet: Duration) -> bool {
        let typed = matches!(self, Self::Person(at) if at.elapsed() < quiet);
        if !typed {
            *self = Self::Lent;
        }
        !typed
    }
}

impl Managed {
    /// A key of the person's; whether it may go in.
    pub(super) fn key(&self, hooks: &dyn SupervisorHooks) -> bool {
        let was = {
            let mut hold = lock(&self.hold);
            let was = *hold;
            if was != Hold::Quoll {
                *hold = Hold::Person(Instant::now());
            }
            was
        };
        if was == Hold::Lent {
            hooks.taken_again(&self.run_id);
        }
        was != Hold::Quoll
    }
}

impl Supervisor {
    pub fn set_taken_over(&self, run_id: &str, on: bool) {
        if let Some(m) = self.get(run_id) {
            let now = if on {
                Hold::Person(Instant::now())
            } else {
                Hold::Quoll
            };
            // Lent and taken again, a line they were in the middle of is still in the box.
            if std::mem::replace(&mut *lock(&m.hold), now) != Hold::Lent {
                *lock(&m.typed) = typed_lines::LineBuffer::default();
            }
        }
    }

    /// The daemon hands the run back by itself; the person's next key takes it over again. `false`
    /// when they typed within `quiet`, after the daemon looked: it stays theirs.
    pub fn lend(&self, run_id: &str, quiet: Duration) -> bool {
        self.get(run_id).is_none_or(|m| lock(&m.hold).lend(quiet))
    }

    /// How long the person has touched no key; `None` when they do not have the terminal, whatever
    /// the run's row says.
    #[must_use]
    pub fn untouched(&self, run_id: &str) -> Option<Duration> {
        match *lock(&self.get(run_id)?.hold) {
            Hold::Person(at) => Some(at.elapsed()),
            Hold::Quoll | Hold::Lent => None,
        }
    }
}

/// Whether `bytes` are nothing but mouse reports: `ESC [ < 64;10;5 M`, or the older `ESC [ M` and
/// three bytes. A program that asked for the mouse, as Claude does, gets one for each click and
/// each notch of the wheel.
pub(super) fn only_mouse(bytes: &[u8]) -> bool {
    let mut rest = bytes;
    while !rest.is_empty() {
        let Some(after) = report(rest) else {
            return false;
        };
        rest = after;
    }
    !bytes.is_empty()
}

/// What follows the mouse report that `bytes` begin with.
fn report(bytes: &[u8]) -> Option<&[u8]> {
    if let Some(old) = bytes.strip_prefix(b"\x1b[M") {
        return old.get(3..);
    }
    let sgr = bytes.strip_prefix(b"\x1b[<")?;
    let end = sgr.iter().position(|b| !b.is_ascii_digit() && *b != b';')?;
    matches!(sgr.get(end), Some(b'M' | b'm')).then(|| sgr.get(end + 1..))?
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Hold, only_mouse};

    #[test]
    fn a_key_typed_as_it_goes_back_keeps_it_theirs() {
        let minute = Duration::from_secs(60);
        let now = Hold::Person(Instant::now());
        let mut hold = now;
        assert!(!hold.lend(minute));
        assert_eq!(hold, now);
        assert!(hold.lend(Duration::ZERO));
        assert_eq!(hold, Hold::Lent);
        assert!(Hold::Quoll.lend(minute));
    }

    #[test]
    fn clicks_and_the_wheel_are_no_typing() {
        assert!(only_mouse(b"\x1b[<0;12;5M\x1b[<0;12;5m"));
        assert!(only_mouse(&b"\x1b[<65;12;5M".repeat(3)));
        assert!(only_mouse(b"\x1b[<32;13;6M"));
        assert!(only_mouse(b"\x1b[M !!"));
        for typed in [
            &b""[..],
            b"a",
            b"\r",
            b"\x1b",
            b"\x1b[A",
            b"\x1b[<0;12;5Mx",
            b"\x1b[<0;12",
            b"\x1b[200~\x1b[<0;1;1M\x1b[201~",
        ] {
            assert!(!only_mouse(typed), "{typed:?}");
        }
    }
}
