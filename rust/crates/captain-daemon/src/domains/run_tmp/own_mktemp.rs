//! `mktemp` for agents on the Mac. Apple's makes `tmp.XXXX` in the user's one folder for all programs,
//! whatever `$TMPDIR` says. A verifier that wanted its copy back took "the newest tmp.*" there and removed
//! it with `rm -rf`; it was its own by luck (real Claude, 12/29).

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

const SCRIPT: &str = include_str!("mktemp.sh");

static WRITING: Mutex<()> = Mutex::new(());

/// The directory with it, for the front of an agent's `PATH`; made in `home` if need be.
pub fn dir_with_mktemp(home: &Path) -> io::Result<PathBuf> {
    let dir = home.join("agent-bin");
    let file = dir.join("mktemp");
    if fs::read_to_string(&file).is_ok_and(|t| t == SCRIPT) {
        return Ok(dir);
    }
    fs::create_dir_all(&dir)?;
    // Beside it first: an agent may run the old one just now.
    let _one = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let new = dir.join(format!(".mktemp-{}", std::process::id()));
    fs::write(&new, SCRIPT)?;
    fs::set_permissions(&new, fs::Permissions::from_mode(0o755))?;
    fs::rename(&new, &file)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::process::Command;

    use super::*;

    #[test]
    fn what_names_no_place_is_made_in_the_runs_own() {
        let home = tempfile::tempdir().unwrap();
        let own = tempfile::tempdir().unwrap();
        let bin = dir_with_mktemp(home.path()).unwrap();
        assert_eq!(dir_with_mktemp(home.path()).unwrap(), bin);
        let rights = fs::metadata(bin.join("mktemp")).unwrap().permissions();
        assert_eq!(rights.mode() & 0o777, 0o755);
        let made = |args: &[&str], tmp: &Path| {
            // Through the shell: this process wrote it, and what a test beside this one started may
            // still hold it open ("Text file busy").
            let mut c = Command::new("/bin/sh");
            c.arg(bin.join("mktemp"));
            let out = c.args(args).env("TMPDIR", tmp).output().unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
            PathBuf::from(String::from_utf8(out.stdout).unwrap().trim())
        };
        for (args, dir, starts) in [
            (&[][..], false, "tmp."),
            (&["-d"], true, "tmp."),
            (&["-t", "check"], false, "check."),
            (&["-dt", "check"], true, "check."),
            (&["-d", "-t", "a b"], true, "a b."),
        ] {
            let at = made(args, own.path());
            assert_eq!(at.parent(), Some(own.path()), "{args:?}");
            assert_eq!(at.is_dir(), dir, "{args:?}");
            let name = at.file_name().unwrap().to_str().unwrap();
            assert!(name.starts_with(starts), "{name}");
        }
        // One that says where goes there.
        let there = home.path().join("x.XXXXXX");
        let at = made(&["-d", there.to_str().unwrap()], own.path());
        assert_eq!(at.parent(), Some(home.path()));
        // Without a place of its own Apple's still finds one.
        if cfg!(target_os = "macos") {
            let at = made(&[], &own.path().join("gone"));
            assert!(at.exists());
            fs::remove_file(at).unwrap();
        }
    }
}
