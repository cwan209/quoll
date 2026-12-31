//! Where a worker writes a text for the person: `<workspace>/Artifacts`, by its whole path. The
//! chat's brief said "in your workspace's `Artifacts/…`" in one of three real runs (12/31), and the
//! worker took that for its own worktree: a file nobody else looks for, a finished task that was
//! checked again for it, two cards. A worker cannot know the folder, Quoll does.

use std::path::Path;

use captain_core::TaskCreateParams;
use captain_protocol::Role;

use super::Tasks;
use crate::domain::Call;
use crate::domains::git::worktrees::ARTIFACTS;

/// `text` with each `Artifacts/…` that starts a path put into `workspace`.
fn whole_paths(text: &str, workspace: &Path) -> String {
    let short = format!("{ARTIFACTS}/");
    let whole = format!("{}/", workspace.join(ARTIFACTS).display());
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(&short) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        // Part of a longer path or word: somebody else's folder, or whole already.
        let goes_on = |c: char| c.is_ascii_alphanumeric() || "/\\._-~".contains(c);
        out.push_str(if out.ends_with(goes_on) {
            &short
        } else {
            &whole
        });
        rest = from.strip_prefix(short.as_str()).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

impl Tasks {
    /// Captain's words for a new task, `Artifacts/…` in them made whole.
    pub(super) async fn say_where_to_write(&self, p: &mut TaskCreateParams, call: &Call) {
        let named = |t: &Option<String>| t.as_ref().is_some_and(|t| t.contains(ARTIFACTS));
        if call.caller.kind != Role::Captain || !(named(&p.brief) || named(&p.acceptance)) {
            return;
        }
        let workspace = self.worktrees.workspace();
        let repo = match (&p.repo, &p.parent_id) {
            _ if p.no_repo == Some(true) => None,
            (Some(repo), _) => self.worktrees.resolve_repo(Some(repo)).await.ok(),
            (None, parent) => self.worktrees.repo_for(parent.as_deref()).await.ok(),
        };
        // A repository with such a folder of its own: the words may well mean that one.
        let own = |r: &String| Path::new(r) != workspace && Path::new(r).join(ARTIFACTS).exists();
        if repo.as_ref().is_some_and(own) {
            return;
        }
        for text in [&mut p.brief, &mut p.acceptance].into_iter().flatten() {
            *text = whole_paths(text, workspace);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_path_that_starts_there_is_made_whole() {
        let whole = |t: &str| whole_paths(t, Path::new("/ws"));
        assert_eq!(
            whole("写到你工作区的 `Artifacts/9811/讲解稿.md`，再登记 Artifacts/9811/讲解稿.md"),
            "写到你工作区的 `/ws/Artifacts/9811/讲解稿.md`，再登记 /ws/Artifacts/9811/讲解稿.md"
        );
        assert_eq!(whole("写到Artifacts/a.md"), "写到/ws/Artifacts/a.md");
        for as_it_was in [
            "/ws/Artifacts/a.md",
            "build/Artifacts/a.md",
            "MyArtifacts/a.md",
            "the Artifacts folder",
            "",
        ] {
            assert_eq!(whole(as_it_was), as_it_was);
        }
    }
}
