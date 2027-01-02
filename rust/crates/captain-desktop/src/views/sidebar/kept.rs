//! What the sidebar remembers about finished tasks: whether their line is open, and which ones the
//! person has seen finished. In `<captain home>/desktop-done.json`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use gpui_kit::{App, BorrowAppContext as _, Global};
use serde::{Deserialize, Serialize};

use crate::ui::saved;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    #[serde(default)]
    pub open: bool,
    /// None before the app has run once with this file.
    #[serde(default)]
    pub seen: Option<HashSet<String>>,
}

/// Where the running app keeps it, and what is there. Tests that install none write no file.
#[derive(Debug)]
pub struct File {
    path: PathBuf,
    kept: Kept,
}

impl Global for File {}

impl File {
    #[must_use]
    pub fn at(path: PathBuf) -> Self {
        let kept = saved::read(&path).unwrap_or_default();
        Self { path, kept }
    }
}

#[must_use]
pub fn path(captain_home: &Path) -> PathBuf {
    captain_home.join("desktop-done.json")
}

pub(super) fn load(cx: &App) -> Kept {
    (cx.try_global::<File>()).map_or_else(Kept::default, |f| f.kept.clone())
}

/// Whether the person has opened the finished main task `id`.
#[must_use]
pub fn is_seen(id: &str, cx: &App) -> bool {
    let seen = cx.try_global::<File>().and_then(|f| f.kept.seen.as_ref());
    seen.is_some_and(|s| s.contains(id))
}

/// Writes only what is new: the store changes many times a minute.
pub(super) fn save<'a>(open: bool, seen: impl Iterator<Item = &'a String>, cx: &mut App) {
    if !cx.has_global::<File>() {
        return;
    }
    let kept = Kept {
        open,
        seen: Some(seen.cloned().collect()),
    };
    cx.update_global(|f: &mut File, _| {
        if f.kept != kept {
            saved::write(&f.path, &kept);
            f.kept = kept;
        }
    });
}
