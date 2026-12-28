//! tmux has one server per person, started by whoever comes first. An agent that ran its dev server
//! in tmux started it, so it was ended with the task, and every window that the person had opened
//! since went with it; where the person's was there first, the agent's server lived on for good
//! (exploratory test with real tmux, 12/28). A worktree has a tmux of its own now.

use std::path::{Path, PathBuf};

use super::Worktrees;

pub(super) const TMUX: &str = "TMUX_TMPDIR";

/// What a Mac takes as the path of a socket.
const MOST: usize = 103;
/// tmux puts `/tmux-<user id>/default` behind it.
const BEHIND: usize = 24;

impl Worktrees {
    /// Beside the worktrees, under the end of its name: the path of a socket is short.
    fn tmux_place(&self, path: &Path) -> Option<PathBuf> {
        let name = path.file_name().filter(|_| self.is_owned(path))?.to_str()?;
        let end = name.get(name.len().saturating_sub(16)..)?;
        Some(self.d.worktrees_dir.with_file_name("tmux").join(end))
    }

    /// `None` where a socket could not be there: tmux works as before.
    pub(super) fn own_tmux(&self, path: &Path) -> Option<String> {
        let at = self.tmux_place(path)?;
        if at.as_os_str().len() + BEHIND > MOST {
            return None;
        }
        // tmux takes the shared place, without a word, where this one does not exist.
        if let Err(e) = std::fs::create_dir_all(&at) {
            tracing::warn!(at = %at.display(), error = %e, "a worktree has no tmux of its own");
            return None;
        }
        at.to_str().map(str::to_owned)
    }

    /// Goes with its worktree.
    pub(super) fn drop_tmux(&self, path: &Path) {
        let Some(at) = self.tmux_place(path).filter(|p| p.is_dir()) else {
            return;
        };
        if let Err(e) = std::fs::remove_dir_all(&at) {
            tracing::warn!(at = %at.display(), error = %e, "a worktree's tmux folder is still there");
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::collections::BTreeMap;

    use serde_json::json;

    use super::super::tests::fx_at;
    use super::*;
    use crate::testkit::create;

    #[tokio::test]
    async fn a_worktree_has_a_tmux_of_its_own_until_it_goes() {
        // A Mac's own temporary folder is too long for a socket.
        let f = fx_at(tempfile::tempdir_in("/tmp").unwrap(), &[]);
        let mut places = Vec::new();
        for title in ["a", "b"] {
            let t = create(&f.store, json!({"title": title}));
            let w = f.wt.ensure(&t.id).await.unwrap();
            let own = f.wt.own_places(Path::new(&w.path), &BTreeMap::new()).await;
            let (_, at) = own.into_iter().find(|(k, _)| k == TMUX).unwrap();
            assert!(Path::new(&at).is_dir(), "{at}");
            places.push((w.path, at));
        }
        assert_ne!(places[0].1, places[1].1);
        f.wt.drop_tmux(Path::new(&places[0].0));
        assert!(!Path::new(&places[0].1).exists());
        assert!(Path::new(&places[1].1).is_dir());
        // The person's own checkout keeps the person's.
        assert_eq!(f.wt.own_tmux(f.wt.workspace()), None);
    }
}
