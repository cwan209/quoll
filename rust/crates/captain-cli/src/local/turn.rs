//! `capi turn <name> -- <command>`: runs the command when nobody else on this machine runs one under
//! the same name. Some tests can run only once at a time: a fixed Docker project, container name or
//! port. Agents of parallel tasks each looked once a minute whether it was free, and two that looked
//! at the same moment ran into each other (Luke, 12/28).
//!
//! The turn is a lock on an open file, so the system gives it back however this process ends.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read as _, Seek as _, Write as _};
use std::os::unix::process::ExitStatusExt as _;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use captain_protocol::{CaptainError, ErrorCode};

use crate::app::Ctx;
use crate::args::{GlobalOpts, usage};
use crate::output::for_terminal;

pub const USAGE: &str = "capi turn <name> -- <command> [args…]";

const LOOK_EVERY: Duration = Duration::from_millis(500);
/// Longer than any suite, so that one that hangs does not hold up the others without a word.
const PATIENCE: Duration = Duration::from_secs(60 * 60);
/// As `capi wait` says it.
const TIMED_OUT: i32 = 8;
/// What an agent may do with these is decided by their own name at the start of its command.
const NOT_BEHIND: [&str; 4] = ["capi", "gh", "git", "quoll"];

fn parse(args: &[String]) -> Result<(&str, &[String]), CaptainError> {
    let wrong = |what: &str| usage(format!("{what}\nusage: {USAGE}"));
    let [name, dashes, command @ ..] = args else {
        return Err(wrong("a name and a command, please"));
    };
    if dashes != "--" {
        return Err(wrong("the command comes after one name and `--`"));
    }
    let fits = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    if name.is_empty() || name.len() > 100 || name.starts_with('.') || !name.chars().all(fits) {
        return Err(wrong(
            "the name is up to 100 letters, digits, `-`, `_` and `.`",
        ));
    }
    let Some(program) = command.first() else {
        return Err(wrong("which command?"));
    };
    let program = program.rsplit('/').next().unwrap_or_default();
    if NOT_BEHIND.contains(&program) {
        return Err(wrong(&format!("{program} needs no turn: run it by itself")));
    }
    Ok((name, command))
}

fn io(what: &str, e: &std::io::Error) -> CaptainError {
    CaptainError::new(ErrorCode::Internal, format!("{what}: {e}"))
}

/// The turn, or `None` when it did not come within `patience`. `waiting` is told once who has it.
fn take(
    file: &Path,
    patience: Duration,
    mut waiting: impl FnMut(&str),
) -> Result<Option<File>, CaptainError> {
    let mut f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)
        .map_err(|e| io(&file.display().to_string(), &e))?;
    let since = Instant::now();
    let mut told = false;
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(Some(f)),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(e)) => return Err(io(&file.display().to_string(), &e)),
        }
        if !told {
            told = true;
            let mut who = String::new();
            // Only for the message.
            let _ = f.rewind().and_then(|()| f.read_to_string(&mut who));
            waiting(who.trim());
        }
        if since.elapsed() >= patience {
            return Ok(None);
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Who has the turn, for those who wait.
fn sign(f: &mut File, command: &[String]) -> std::io::Result<()> {
    let at = std::env::current_dir().unwrap_or_default();
    f.set_len(0)?;
    f.rewind()?;
    writeln!(f, "`{}` in {}", command.join(" "), at.display())
}

pub fn run(args: &[String], ctx: &mut Ctx<'_>, _: &GlobalOpts) -> Result<i32, CaptainError> {
    let (name, command) = parse(args)?;
    let dir = ctx.env.captain_home().join("turns");
    fs::create_dir_all(&dir).map_err(|e| io(&dir.display().to_string(), &e))?;
    let err = &mut *ctx.err;
    let turn = take(&dir.join(name), PATIENCE, |who| {
        let line = format!("capi turn {name}: waiting for {who}");
        let _ = writeln!(err, "{}", for_terminal(&line));
    })?;
    let Some(mut turn) = turn else {
        let line = format!("capi turn {name}: not free after an hour; the command did not run");
        let _ = writeln!(ctx.err, "{}", for_terminal(&line));
        return Ok(TIMED_OUT);
    };
    // Only for the message.
    let _ = sign(&mut turn, command);
    let [program, rest @ ..] = command else {
        return Err(usage(USAGE));
    };
    let status = Command::new(program)
        .args(rest)
        .status()
        .map_err(|e| io(program, &e))?;
    drop(turn);
    Ok(status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or_default()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(ToOwned::to_owned).collect()
    }

    #[test]
    fn a_name_then_the_command() {
        let line = words("bbtest-v1 -- make bbtest-v1 -- x");
        let (name, command) = parse(&line).unwrap();
        assert_eq!(name, "bbtest-v1");
        assert_eq!(command, words("make bbtest-v1 -- x"));
        for wrong in [
            "",
            "bbtest",
            "bbtest --",
            "bbtest make x",
            "../x -- make",
            ".. -- make",
            "a b -- make",
            "x -- git push origin main",
            "x -- /usr/bin/gh pr merge 1",
        ] {
            assert!(parse(&words(wrong)).is_err(), "{wrong}");
        }
    }

    #[test]
    fn one_at_a_time_and_the_next_knows_for_whom_it_waits() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("bbtest");
        let none = Duration::ZERO;
        let mut first = take(&file, none, |_| unreachable!()).unwrap().unwrap();
        sign(&mut first, &words("make bbtest")).unwrap();
        let mut heard = String::new();
        let second = take(&file, none, |who| who.clone_into(&mut heard)).unwrap();
        assert!(second.is_none());
        assert!(heard.starts_with("`make bbtest` in /"), "{heard}");
        let other = take(&d.path().join("other"), none, |_| unreachable!()).unwrap();
        assert!(other.is_some());
        drop(first);
        assert!(take(&file, none, |_| unreachable!()).unwrap().is_some());
    }
}
