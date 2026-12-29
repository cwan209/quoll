//! `capi turn <name> -- <command>`: runs the command when nobody else on this machine runs one under
//! the same name. Some tests can run only once at a time: a fixed Docker project, container name or
//! port. Agents of parallel tasks each looked once a minute whether it was free, and two that looked
//! at the same moment ran into each other (Luke, 12/28).
//!
//! The turn is a lock on an open file, so the system gives it back however this process ends. While
//! an agent waits, the daemon is told, for the app to say so.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read as _, Seek as _, Write as _};
use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};

use captain_client::{CallOptions, Env};
use captain_protocol::{CaptainError, ErrorCode};
use serde_json::{Value, json};

use crate::app::{Ctx, connect};
use crate::args::{GlobalOpts, usage};
use crate::output::for_terminal;

pub const USAGE: &str = "capi turn <name> -- <command> [args…]";

const LOOK_EVERY: Duration = Duration::from_millis(500);
/// The daemon forgets a wait that it does not hear of for a minute.
const TELL_EVERY: Duration = Duration::from_secs(20);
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

/// Who has a turn, as its file says it: the run on the first line, empty for a person, then the
/// command.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Holder {
    run: Option<String>,
    command: String,
}

impl Holder {
    fn read(f: &mut File) -> Self {
        let mut text = String::new();
        // Only for a message: a file that says nothing will do.
        let _ = f.rewind().and_then(|()| f.read_to_string(&mut text));
        let (run, command) = text.split_once('\n').unwrap_or_default();
        Self {
            run: Some(run.to_owned()).filter(|r| !r.is_empty()),
            command: command.trim().to_owned(),
        }
    }
}

/// A place in the line for a turn. Whoever happened to look first got it, and one agent waited almost
/// seven minutes while three that came later went before it (real Claude, 12/29). The file is locked
/// as long as its process waits, so one that was killed holds up nobody.
#[derive(Debug)]
struct Place {
    file: PathBuf,
    _lock: File,
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
    }
}

impl Place {
    fn take(turn: &Path) -> std::io::Result<Self> {
        let name = turn.file_name().unwrap_or_default().to_string_lossy();
        // No turn has a name that starts with a dot.
        let line = turn.with_file_name(format!(".{name}.line"));
        fs::create_dir_all(&line)?;
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        let own = format!("{:030}-{}", now.as_nanos(), std::process::id());
        // Under its name only once it is locked: unlocked it would count as left behind.
        let unready = line.join(format!(".{own}"));
        let lock = File::create(&unready)?;
        lock.lock()?;
        let file = line.join(own);
        fs::rename(&unready, &file)?;
        Ok(Self { file, _lock: lock })
    }

    /// Whether nobody who waits came earlier.
    fn is_first(&self) -> bool {
        let Some(entries) = self.file.parent().and_then(|d| fs::read_dir(d).ok()) else {
            return true;
        };
        let earlier = entries.flatten().map(|e| e.path()).filter(|p| {
            let hidden = |n: &std::ffi::OsStr| n.to_string_lossy().starts_with('.');
            *p < self.file && !p.file_name().is_some_and(hidden)
        });
        // One that is gone by now had its turn.
        let waits = |p: &PathBuf| match File::open(p).map(|f| f.try_lock()) {
            Ok(Ok(())) => {
                let _ = fs::remove_file(p);
                false
            }
            Ok(Err(_)) => true,
            Err(_) => false,
        };
        !earlier.into_iter().any(|p| waits(&p))
    }
}

/// The turn, or `None` when it did not come within `patience`. `waiting` is told who has it, again
/// after every [`TELL_EVERY`] and when another one has it; `true` says that it is the first time.
fn take(
    file: &Path,
    patience: Duration,
    mut waiting: impl FnMut(&Holder, bool),
) -> Result<Option<File>, CaptainError> {
    let mut f = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)
        .map_err(|e| io(&file.display().to_string(), &e))?;
    let place = Place::take(file).map_err(|e| io("the line for the turn", &e))?;
    let since = Instant::now();
    let mut told: Option<(Instant, Holder)> = None;
    loop {
        if place.is_first() {
            match f.try_lock() {
                Ok(()) => return Ok(Some(f)),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(e)) => return Err(io(&file.display().to_string(), &e)),
            }
        }
        let who = Holder::read(&mut f);
        if (told.as_ref()).is_none_or(|(at, was)| at.elapsed() >= TELL_EVERY || *was != who) {
            waiting(&who, told.is_none());
            told = Some((Instant::now(), who));
        }
        if since.elapsed() >= patience {
            return Ok(None);
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Who has the turn, for those who wait.
fn sign(f: &mut File, run: &str, command: &[String]) -> std::io::Result<()> {
    let at = std::env::current_dir().unwrap_or_default();
    f.set_len(0)?;
    f.rewind()?;
    writeln!(f, "{run}\n`{}` in {}", command.join(" "), at.display())
}

/// Tells the daemon that this run waits, or no longer. Without a daemon it waits all the same.
fn tell(env: &Env, waits: &Value) {
    if env.get("CAPTAIN_RUN_ID").is_some()
        && let Ok(conn) = connect(env)
    {
        let _ = conn.call("run.heartbeat", waits, &CallOptions::default());
    }
}

pub fn run(args: &[String], ctx: &mut Ctx<'_>, _: &GlobalOpts) -> Result<i32, CaptainError> {
    let (name, command) = parse(args)?;
    let dir = ctx.env.captain_home().join("turns");
    fs::create_dir_all(&dir).map_err(|e| io(&dir.display().to_string(), &e))?;
    let (env, err) = (&ctx.env, &mut *ctx.err);
    let mut waited = false;
    let turn = take(&dir.join(name), PATIENCE, |who, first| {
        waited = true;
        if first {
            let line = format!("capi turn {name}: waiting for {}", who.command);
            let _ = writeln!(err, "{}", for_terminal(&line));
        }
        let mut waits = json!({ "waitsFor": name });
        if let Some(run) = &who.run {
            waits["waitsForRun"] = run.as_str().into();
        }
        tell(env, &waits);
    })?;
    if waited {
        tell(env, &json!({}));
    }
    let Some(mut turn) = turn else {
        let line = format!("capi turn {name}: not free after an hour; the command did not run");
        let _ = writeln!(ctx.err, "{}", for_terminal(&line));
        return Ok(TIMED_OUT);
    };
    // Only for the message.
    let _ = sign(
        &mut turn,
        ctx.env.get("CAPTAIN_RUN_ID").unwrap_or_default(),
        command,
    );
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
        let mut first = take(&file, none, |_, _| unreachable!()).unwrap().unwrap();
        sign(&mut first, "r_1", &words("make bbtest")).unwrap();
        let mut heard = Holder::default();
        let second = take(&file, none, |who, first| {
            assert!(first);
            heard.run.clone_from(&who.run);
            heard.command.clone_from(&who.command);
        });
        assert!(second.unwrap().is_none());
        assert_eq!(heard.run.as_deref(), Some("r_1"));
        assert!(heard.command.starts_with("`make bbtest` in /"), "{heard:?}");
        let other = take(&d.path().join("other"), none, |_, _| unreachable!()).unwrap();
        assert!(other.is_some());
        drop(first);
        // With patience: a child that another test starts right now has a copy of the lock until its exec.
        let next = take(&file, Duration::from_secs(10), |_, _| {});
        assert!(next.unwrap().is_some());
    }

    #[test]
    fn who_came_first_goes_first_and_the_dead_hold_up_nobody() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("bbtest");
        let dead = Place::take(&file).unwrap();
        let left = dead.file.clone();
        // Killed: its lock is gone and its file is not.
        let copy = d.path().join("copy");
        fs::rename(&left, &copy).unwrap();
        drop(dead);
        fs::rename(&copy, &left).unwrap();
        let first = Place::take(&file).unwrap();
        let second = Place::take(&file).unwrap();
        let soon = |p: &Place| {
            // As above: a child of another test may have a copy of a lock for a moment.
            (0..100).any(|_| {
                p.is_first() || {
                    std::thread::sleep(Duration::from_millis(100));
                    false
                }
            })
        };
        assert!(soon(&first));
        assert!(!left.exists());
        assert!(!second.is_first());
        // Nobody has the turn, and still a third one waits behind the two.
        assert!(take(&file, Duration::ZERO, |_, _| {}).unwrap().is_none());
        drop(first);
        assert!(soon(&second));
    }
}
