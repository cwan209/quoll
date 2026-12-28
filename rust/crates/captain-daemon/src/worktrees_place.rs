//! Where the worktrees of `~/.captain` really are. A path with a hidden folder in it is not like any
//! other: Express answers 404 for every `res.sendFile(<absolute path>)` below one, so code that
//! works in the person's checkout failed in every task's (exploratory test, 12/28). Programs see the
//! real path of their directory, so `~/.captain/worktrees` is a link to a folder of a plain name in
//! `~/Library`, which Spotlight leaves out. All else goes on using the path in Captain's home.

use std::io;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};

const PLACE: &str = "Library/Quoll";

fn is_hidden(p: &Path) -> bool {
    p.iter().any(|c| c.to_string_lossy().starts_with('.'))
}

/// The folder for the worktrees of `home`; `None` when they are well where they are, or when there
/// is no better place.
fn place_for(home: &Path, user_home: &Path) -> Option<PathBuf> {
    let name = home.strip_prefix(user_home).ok()?.to_str()?;
    let name = name.strip_prefix('.').filter(|n| !n.contains('/'))?;
    let ok = !name.is_empty() && !is_hidden(user_home) && user_home.join("Library").is_dir();
    ok.then(|| user_home.join(PLACE).join(name).join("worktrees"))
}

/// Links the `worktrees` folder to its place and takes the worktrees there along. No agent runs yet,
/// every path Quoll and git keep of them leads through the link, and Claude finds a conversation
/// from any folder.
pub fn settle(home: &Path, worktrees: &Path, user_home: &Path) -> io::Result<()> {
    let Some(place) = place_for(home, user_home) else {
        return Ok(());
    };
    let make = || {
        std::fs::create_dir_all(&place)?;
        std::fs::set_permissions(&place, std::fs::Permissions::from_mode(0o700))
    };
    if let Ok(to) = std::fs::read_link(worktrees) {
        // The person may have cleaned up in there. A link of their own is left alone.
        return if to == place { make() } else { Ok(()) };
    }
    make()?;
    if worktrees.is_dir() {
        // Replaces an empty folder only, and moves nothing to another disk.
        std::fs::rename(worktrees, &place)?;
    }
    symlink(&place, worktrees).inspect_err(|_| {
        let _ = std::fs::rename(&place, worktrees);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user_home(library: bool) -> tempfile::TempDir {
        let d = tempfile::Builder::new().prefix("u").tempdir().unwrap();
        std::fs::create_dir(d.path().join(".captain")).unwrap();
        if library {
            std::fs::create_dir(d.path().join("Library")).unwrap();
        }
        d
    }

    #[test]
    fn worktrees_get_a_place_without_a_hidden_folder() {
        let d = user_home(true);
        let home = d.path().join(".captain");
        let wt = home.join("worktrees");
        let place = d.path().join("Library/Quoll/captain/worktrees");
        settle(&home, &wt, d.path()).unwrap();
        assert_eq!(std::fs::read_link(&wt).unwrap(), place);
        std::fs::create_dir(wt.join("t_1")).unwrap();
        assert!(place.join("t_1").is_dir());
        // Again, as at every start; and after somebody cleaned up.
        settle(&home, &wt, d.path()).unwrap();
        assert!(place.join("t_1").is_dir());
        std::fs::remove_dir_all(d.path().join("Library/Quoll")).unwrap();
        settle(&home, &wt, d.path()).unwrap();
        assert!(wt.is_dir());
    }

    #[test]
    fn worktrees_that_are_there_come_along() {
        let d = user_home(true);
        let home = d.path().join(".captain");
        let wt = home.join("worktrees");
        std::fs::create_dir_all(wt.join("t_1")).unwrap();
        settle(&home, &wt, d.path()).unwrap();
        assert!(wt.is_symlink() && wt.join("t_1").is_dir());
        assert!(
            d.path()
                .join("Library/Quoll/captain/worktrees/t_1")
                .is_dir()
        );
    }

    #[test]
    fn nothing_is_lost_when_the_place_is_taken() {
        let d = user_home(true);
        let home = d.path().join(".captain");
        let wt = home.join("worktrees");
        let place = d.path().join("Library/Quoll/captain/worktrees");
        std::fs::create_dir_all(wt.join("t_1")).unwrap();
        std::fs::create_dir_all(place.join("t_2")).unwrap();
        assert!(settle(&home, &wt, d.path()).is_err());
        assert!(!wt.is_symlink() && wt.join("t_1").is_dir() && place.join("t_2").is_dir());
    }

    #[test]
    fn other_homes_keep_their_worktrees() {
        let d = user_home(false);
        let home = d.path().join(".captain");
        settle(&home, &home.join("worktrees"), d.path()).unwrap();
        assert!(!home.join("worktrees").exists());
        let d = user_home(true);
        for name in ["captain", ".config/captain"] {
            assert_eq!(place_for(&d.path().join(name), d.path()), None);
        }
        assert_eq!(place_for(Path::new("/srv/.captain"), d.path()), None);
    }
}
