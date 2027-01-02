//! Whether the person is at Quoll, and for how long they were not. Coming back to it after other work
//! is when they have to find out again what goes on (Luke 1/2, docs on task switching); only then may
//! a list change its order, and what happened meanwhile is said once.
//!
//! Being here is a key, a click or the pointer moving in the window while it is the active one.
//! The last moment is kept in a file, so that time with the app closed counts.

use std::cell::Cell;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{App, BorrowAppContext as _, Global};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::ui::saved;

/// A shorter time is a look at something else, not an absence.
pub const AWAY: Duration = Duration::from_secs(10 * 60);
/// How often the file is written while the person is here.
const KEEP_EVERY: i64 = 60;

/// From when to when the person was not here, in seconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Away {
    pub from: i64,
    pub to: i64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Saved {
    last: i64,
}

/// Set by the running app. Without one (most tests) nobody is ever away.
#[derive(Debug)]
pub struct Here {
    file: PathBuf,
    /// When the person was last here; 0 before the app first ran.
    last: Cell<i64>,
    written: Cell<i64>,
    away: Option<Away>,
    /// Nothing was done yet since.
    looking: Cell<bool>,
}

impl Global for Here {}

#[must_use]
pub fn path(captain_home: &Path) -> PathBuf {
    captain_home.join("desktop-here.json")
}

impl Here {
    #[must_use]
    pub fn at(file: PathBuf) -> Self {
        let Saved { last } = saved::read(&file).unwrap_or_default();
        Self {
            file,
            last: Cell::new(last),
            written: Cell::new(last),
            away: None,
            looking: Cell::new(false),
        }
    }

    /// The absence the person came back from last, since the app was opened.
    #[must_use]
    pub const fn away(&self) -> Option<Away> {
        self.away
    }
}

fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// The person did something in the window. Called with every move of the pointer, so it tells
/// those who watch [`Here`] only when they came back.
pub fn is_here(cx: &mut App) {
    is_here_at(now(), cx);
}

/// [`is_here`] at a time of a test's choice.
pub fn is_here_at(now: i64, cx: &mut App) {
    let Some(here) = cx.try_global::<Here>() else {
        return;
    };
    let from = here.last.replace(now);
    if now - here.written.get() >= KEEP_EVERY {
        here.written.set(now);
        saved::write(&here.file, &Saved { last: now });
    }
    let gone = u64::try_from(now - from).unwrap_or_default();
    if from > 0 && gone >= AWAY.as_secs() {
        cx.update_global(|h: &mut Here, _| {
            h.away = Some(Away { from, to: now });
            h.looking.set(true);
        });
    }
}

/// The person pressed a key or the mouse. How long after coming back the first of these is says
/// whether the page told them where things stand: kept on this machine only.
pub fn acts(cx: &mut App) {
    acts_at(now(), cx);
}

/// [`acts`] at a time of a test's choice.
pub fn acts_at(now: i64, cx: &mut App) {
    is_here_at(now, cx);
    let Some(here) = cx.try_global::<Here>() else {
        return;
    };
    // The press that brought them back is none.
    let Some(away) = here.away.filter(|a| a.to < now) else {
        return;
    };
    if here.looking.replace(false) {
        let file = here.file.with_file_name("desktop-returns.jsonl");
        let line = json!({"away": away.to - away.from, "cameBack": away.to, "firstActAfter": now - away.to});
        let out = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file);
        // Best effort, as all the app's own files.
        let _ = out.and_then(|mut f| writeln!(f, "{line}"));
    }
}
