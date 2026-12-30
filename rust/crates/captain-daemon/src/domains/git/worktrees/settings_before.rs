//! What an agent changes in `.git/config` stays for the person and every later task. Two such
//! changes nobody meant (exploratory test, 12/27): a test that runs `git config user.email
//! test@example.com`, after which the person's own commits carry that name, and `git filter-repo`,
//! which removes `origin` (or whatever the remote is called), so that finished work went into the local main without a PR.
//! So both are noted before an agent gets a worktree, and put back while there are worktrees.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::remote::remote_in;
use super::{Worktrees, mkdir_private};

fn head_of(remote: &str) -> String {
    format!("refs/remotes/{remote}/HEAD")
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Settings {
    /// All of `.git/config`, in its order.
    all: Vec<(String, String)>,
    /// What the remote's `HEAD` points at: the default branch is read from it.
    origin_head: String,
}

impl Settings {
    fn get(&self, key: &str) -> Option<&str> {
        let last = self.all.iter().rev().find(|(k, _)| k == key);
        last.map(|(_, v)| v.as_str())
    }

    fn about(&self, remote: &str) -> impl Iterator<Item = &(String, String)> {
        let start = format!("remote.{remote}.");
        self.all.iter().filter(move |(k, _)| k.starts_with(&start))
    }

    /// The branches that pull from `remote`.
    fn followers(&self, remote: &str) -> impl Iterator<Item = &str> {
        let from = self.all.iter().filter(move |(_, v)| v == remote);
        from.filter_map(|(k, _)| k.strip_suffix(".remote"))
            .filter(|k| k.starts_with("branch."))
    }

    /// The remote that work went to and that is gone. Renamed is not removed.
    fn lost_remote(&self, before: &Self) -> Option<String> {
        let name = remote_in(&before.all)?;
        let url = before.get(&format!("remote.{name}.url"))?;
        let gone = self.about(&name).next().is_none()
            && !(self.all.iter()).any(|(k, v)| k.starts_with("remote.") && v == url);
        gone.then_some(name)
    }
}

/// An address no person has: git's own example, a test's, or the agent's. Any other one may be the
/// person's, who set it while a task ran.
fn made_up(email: &str) -> bool {
    let email = email.trim().to_ascii_lowercase();
    let Some((who, domain)) = email.rsplit_once('@') else {
        return true;
    };
    let mut parts = domain.rsplit('.');
    let (top, name) = (parts.next().unwrap_or_default(), parts.next());
    let agents = ["noreply", "claude", "codex"].contains(&who)
        && ["anthropic.com", "openai.com"].contains(&domain);
    agents
        || ["example", "test", "invalid", "local", "localhost"].contains(&top)
        || name.is_none_or(|n| ["example", "test"].contains(&n))
}

impl Worktrees {
    /// `common` is the repository's git directory; `new`: an agent is about to get a worktree.
    pub(super) async fn mind_settings(&self, repo: &Path, common: &Path, new: bool) {
        let file = self.settings_file(common);
        let _held = self.settings.lock().await;
        let before = std::fs::read(&file).ok();
        let before = before.and_then(|b| serde_json::from_slice::<Settings>(&b).ok());
        let agents = self.agents_at_work(common);
        if before.is_none() && !new {
            return;
        }
        let Some(mut now) = self.settings_of(repo, common).await else {
            return;
        };
        // Without worktrees it was the person.
        if let Some(before) = before.filter(|_| agents)
            && self.put_back(repo, common, &before, &now).await
        {
            now = self.settings_of(repo, common).await.unwrap_or(now);
        }
        let done = if new {
            let text = serde_json::to_vec(&now).unwrap_or_default();
            let dir = file.parent().unwrap_or(&file);
            mkdir_private(dir).and_then(|()| {
                std::fs::write(&file, text).map_err(|e| super::internal(e.to_string()))
            })
        } else {
            if !agents {
                let _ = std::fs::remove_file(&file);
            }
            Ok(())
        };
        if let Err(e) = done {
            tracing::warn!(repo = %repo.display(), error = %e, "the repository's settings were not noted");
        }
    }

    /// The repository has a worktree of ours; the person may have some too.
    fn agents_at_work(&self, common: &Path) -> bool {
        // Git writes the real path, also where ours goes through a link.
        let ours = [
            Some(self.d.worktrees_dir.clone()),
            self.d.worktrees_dir.canonicalize().ok(),
        ];
        let all = std::fs::read_dir(common.join("worktrees"));
        all.into_iter().flatten().flatten().any(|e| {
            let place = std::fs::read_to_string(e.path().join("gitdir")).unwrap_or_default();
            // `<ours>/<task>/.git`
            let dir = Path::new(place.trim()).ancestors().nth(2);
            ours.iter().flatten().any(|o| dir == Some(o))
        })
    }

    fn settings_file(&self, common: &Path) -> PathBuf {
        let dir = self.d.worktrees_dir.with_file_name("settings-before");
        dir.join(super::hooks_kept::id_of(common))
    }

    async fn settings_of(&self, repo: &Path, common: &Path) -> Option<Settings> {
        let config = common.join("config").to_string_lossy().into_owned();
        let args = ["config", "--file", &config, "--null", "--list"];
        let list = self.raw(repo, &args).await;
        if list.code != 0 {
            return None;
        }
        let entries = list.stdout.split('\0').filter(|e| !e.is_empty());
        let pair = |e: &str| {
            let (k, v) = e.split_once('\n').unwrap_or((e, "true"));
            (k.to_owned(), v.to_owned())
        };
        let all: Vec<_> = entries.map(pair).collect();
        let origin_head = match remote_in(&all) {
            Some(remote) => {
                let head = ["symbolic-ref", "--quiet", &head_of(&remote)];
                self.raw(repo, &head).await.stdout.trim().to_owned()
            }
            None => String::new(),
        };
        Some(Settings { all, origin_head })
    }

    /// Whether anything had to be.
    async fn put_back(
        &self,
        repo: &Path,
        common: &Path,
        before: &Settings,
        now: &Settings,
    ) -> bool {
        let config = common.join("config").to_string_lossy().into_owned();
        let email = now.get("user.email");
        let named = email.is_some_and(made_up) && email != before.get("user.email");
        if named {
            for key in ["user.email", "user.name"] {
                match before.get(key) {
                    Some(old) => {
                        self.correct(repo, &config, &["--replace-all", key, old])
                            .await;
                    }
                    None if now.get(key).is_some() => {
                        self.correct(repo, &config, &["--unset-all", key]).await;
                    }
                    None => {}
                }
            }
        }
        let lost = now.lost_remote(before);
        if let Some(name) = &lost {
            for (key, value) in before.about(name) {
                self.correct(repo, &config, &["--add", key, value]).await;
            }
            // Git forgot that these pull from it. One that the person set anew is left alone.
            for branch in before.followers(name) {
                let (remote, merge) = (format!("{branch}.remote"), format!("{branch}.merge"));
                if let (None, Some(from)) = (now.get(&remote), before.get(&merge)) {
                    self.correct(repo, &config, &[&remote, name]).await;
                    self.correct(repo, &config, &[&merge, from]).await;
                }
            }
            let all = format!("+refs/heads/*:refs/remotes/{name}/*");
            let got = self.fetch(repo, &all, None).await;
            if !before.origin_head.is_empty() {
                let head = ["symbolic-ref", &head_of(name), &before.origin_head];
                self.raw(repo, &head).await;
            }
            tracing::warn!(repo = %repo.display(), fetched = got.code == 0, remote = name, "a remote was removed: put back");
        }
        named || lost.is_some()
    }
}

#[cfg(test)]
#[path = "settings_before_tests.rs"]
mod tests;
