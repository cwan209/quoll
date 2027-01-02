//! Changing one thing in the person's `config.json`, for what the app lets them choose with a click.

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use captain_protocol::{CaptainError, ErrorCode};
use serde_json::{Map, Value};

use crate::files::write_private;

/// One writer at a time: each reads the file, changes one name and writes it whole.
static WRITING: Mutex<()> = Mutex::new(());

pub(super) fn broken(what: &str) -> CaptainError {
    CaptainError::new(ErrorCode::Conflict, format!("config.json {what}"))
        .with_hint("mend ~/.captain/config.json first; `capi doctor` says what is wrong")
}

/// `raw` after `edit`. Everything else stays, in its order.
pub(super) fn edited(
    raw: &str,
    edit: impl FnOnce(&mut Map<String, Value>) -> Result<(), CaptainError>,
) -> Result<String, CaptainError> {
    let mut all: Map<String, Value> = if raw.trim().is_empty() {
        Map::new()
    } else {
        serde_json::from_str(raw).map_err(|e| broken(&format!("cannot be read: {e}")))?
    };
    edit(&mut all)?;
    serde_json::to_string_pretty(&all)
        .map(|s| s + "\n")
        .map_err(|e| broken(&e.to_string()))
}

/// Does `edit` to the file in `home`, which need not be there yet.
pub(super) fn change(
    home: &Path,
    edit: impl FnOnce(&mut Map<String, Value>) -> Result<(), CaptainError>,
) -> Result<(), CaptainError> {
    let _one = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let path = home.join("config.json");
    // Kept in a dotfiles repository by some: the link stays, the file behind it changes.
    let path = path.canonicalize().unwrap_or(path);
    let internal = |e: std::io::Error| {
        CaptainError::new(ErrorCode::Internal, format!("{}: {e}", path.display()))
    };
    let raw = match std::fs::read_to_string(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        read => read.map_err(internal)?,
    };
    write_private(&path, edited(&raw, edit)?.as_bytes()).map_err(internal)
}
