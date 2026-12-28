//! A repository says which Node it needs in `.nvmrc` or `.node-version`. In the person's terminal
//! nvm or fnm puts that one first in `PATH`, by a shell function that nothing here runs: every task
//! got the Node that was first when Quoll was installed, and none at all once that version was
//! uninstalled (exploratory test with real nvm, 12/28). Volta, asdf and mise need no help: their
//! programs look at the folder themselves.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub(super) const PATH: &str = "PATH";
type Version = [u64; 3];

/// The versions a manager installed, each with the folder of its programs.
type Installed = Vec<(Version, PathBuf)>;

/// `v20`, `20.11`, `20.11.1`: as many numbers as were given.
fn numbers(name: &str) -> Option<Vec<u64>> {
    let name = name.strip_prefix('v').unwrap_or(name);
    let parts: Option<Vec<u64>> = name.split('.').map(|n| n.parse().ok()).collect();
    parts.filter(|p| p.len() <= 3)
}

struct Manager {
    root: PathBuf,
    /// Below `root`, and below each version there.
    versions: &'static str,
    bin: &'static str,
}

impl Manager {
    fn all(env: &BTreeMap<String, String>) -> Vec<Self> {
        let set = |k: &str| env.get(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let home = set("HOME").unwrap_or_default();
        let nvm =
            [set("NVM_DIR"), Some(home.join(".nvm"))].map(|root| (root, "versions/node", "bin"));
        let fnm = [
            set("FNM_DIR"),
            Some(home.join(".local/share/fnm")),
            Some(home.join("Library/Application Support/fnm")),
            Some(home.join(".fnm")),
        ]
        .map(|root| (root, "node-versions", "installation/bin"));
        nvm.into_iter()
            .chain(fnm)
            .filter_map(|(root, versions, bin)| {
                Some(Self {
                    root: root.filter(|r| r.is_absolute())?,
                    versions,
                    bin,
                })
            })
            .collect()
    }

    fn installed(&self) -> Installed {
        let Ok(dir) = std::fs::read_dir(self.root.join(self.versions)) else {
            return Vec::new();
        };
        dir.flatten()
            .filter_map(|e| {
                let v: Version = numbers(e.file_name().to_str()?)?.try_into().ok()?;
                let bin = e.path().join(self.bin);
                bin.join("node").exists().then_some((v, bin))
            })
            .collect()
    }

    /// What `wanted` stands for here. nvm keeps `default` and `lts/iron` as files, one may name another.
    fn find(&self, wanted: &str) -> Option<PathBuf> {
        let mut wanted = wanted.to_owned();
        let mut installed = self.installed();
        installed.sort();
        let mut asked_by_name = false;
        for _ in 0..5 {
            if matches!(wanted.as_str(), "node" | "stable" | "latest") {
                return installed.pop().map(|(_, bin)| bin);
            }
            if let Some(mut n) = numbers(&wanted) {
                if asked_by_name {
                    // `lts/iron` is the newest 20 there is, an older 20 is still the line meant.
                    n.truncate(1);
                }
                let fits = |v: &Version| v.starts_with(&n);
                return installed
                    .into_iter()
                    .rfind(|(v, _)| fits(v))
                    .map(|(_, b)| b);
            }
            if wanted.split('/').any(|part| part == "..") || wanted.starts_with('/') {
                return None;
            }
            let alias = std::fs::read_to_string(self.root.join("alias").join(&wanted)).ok()?;
            asked_by_name = wanted.starts_with("lts/");
            alias.trim().clone_into(&mut wanted);
        }
        None
    }
}

/// What the repository asks for: at its top or, with nothing there, in the folders right below, if
/// they agree (`web/.nvmrc` beside a server in another language).
fn asked(worktree: &Path) -> Option<String> {
    if let Some(top) = asked_in(worktree) {
        return Some(top);
    }
    let below = std::fs::read_dir(worktree).ok()?.flatten();
    let below = below.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    let mut all: Vec<String> = below
        .filter(|e| e.file_name() != "node_modules")
        .filter_map(|e| asked_in(&e.path()))
        .collect();
    all.dedup();
    all.pop().filter(|_| all.is_empty())
}

/// The first line that says something.
fn asked_in(worktree: &Path) -> Option<String> {
    [".nvmrc", ".node-version"].iter().find_map(|f| {
        let text = std::fs::read_to_string(worktree.join(f)).ok()?;
        let mut lines = text
            .lines()
            .map(|l| l.split('#').next().unwrap_or("").trim());
        lines.find(|l| !l.is_empty()).map(str::to_owned)
    })
}

fn has_node(path: &str) -> bool {
    std::env::split_paths(path).any(|dir| dir.join("node").exists())
}

/// `PATH` with the Node that the repository at `worktree` asks for in front; the person's default
/// one where it asks for nothing and `PATH` has none any more. `None`: it is right as it is, or that
/// version is not installed.
pub(super) fn path_with_node(worktree: &Path, env: &BTreeMap<String, String>) -> Option<String> {
    let path = env.get(PATH)?;
    let managers = Manager::all(env);
    let found = |wanted: &str| managers.iter().find_map(|m| m.find(wanted));
    let bin = match asked(worktree) {
        Some(wanted) => found(&wanted)?,
        None if has_node(path) => return None,
        None => found("default").or_else(|| found("node"))?,
    };
    let bin = bin.to_str().filter(|b| !b.contains(':'))?;
    (path.split(':').next() != Some(bin)).then(|| format!("{bin}:{path}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn write(at: &Path, text: &str) {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    #[test]
    fn the_node_that_the_repository_asks_for_comes_first() {
        let d = tempfile::tempdir().unwrap();
        let (home, repo) = (d.path().join("home"), d.path().join("repo"));
        let nvm = home.join(".nvm");
        for v in ["v18.20.1", "v20.9.0", "v20.11.1", "v22.3.0"] {
            write(&nvm.join("versions/node").join(v).join("bin/node"), "");
        }
        write(&nvm.join("alias/default"), "20\n");
        write(&nvm.join("alias/lts/*"), "lts/iron\n");
        write(&nvm.join("alias/lts/iron"), "v20.20.2\n");
        write(&nvm.join("alias/lts/krypton"), "v24.1.0\n");
        let fnm = home.join(".local/share/fnm/node-versions/v24.0.1/installation/bin");
        write(&fnm.join("node"), "");
        write(&home.join("bin/node"), "");
        std::fs::create_dir_all(&repo).unwrap();

        let first = |path: &str| {
            let env = [("HOME", home.to_str().unwrap()), (PATH, path)];
            let env = env.map(|(k, v)| (k.to_owned(), v.to_owned())).into();
            let all = path_with_node(&repo, &env)?;
            let bin = all.strip_suffix(&format!(":{path}")).unwrap();
            let shown = bin.strip_prefix(home.to_str().unwrap()).unwrap();
            Some(
                shown
                    .split('/')
                    .find(|p| p.starts_with('v') && *p != "versions")?
                    .to_owned(),
            )
        };
        let person = home.join("bin").display().to_string();
        assert_eq!(first(&person), None, "it asks for nothing");
        let gone = first("/gone/v16.0.0/bin");
        assert_eq!(gone.as_deref(), Some("v20.11.1"), "the default");
        for (asks, gets) in [
            ("20\n", Some("v20.11.1")),
            ("v20.9.0", Some("v20.9.0")),
            ("# why\n18 # old\n", Some("v18.20.1")),
            ("lts/*", Some("v20.11.1")),
            ("node", Some("v22.3.0")),
            ("24", Some("v24.0.1")),
            ("20.10", None),
            ("2", None),
            ("../../x", None),
            ("system", None),
        ] {
            write(&repo.join(".nvmrc"), asks);
            assert_eq!(first(&person).as_deref(), gets, "{asks}");
        }
        std::fs::rename(repo.join(".nvmrc"), repo.join(".node-version")).unwrap();
        write(&repo.join(".node-version"), "22.3.0");
        let at = nvm.join("versions/node/v22.3.0/bin").display().to_string();
        assert_eq!(first(&at), None, "first already");
        assert_eq!(first(&person).as_deref(), Some("v22.3.0"));
        std::fs::remove_file(repo.join(".node-version")).unwrap();
        for folder in ["web", "admin"] {
            write(&repo.join(folder).join(".nvmrc"), "18");
            assert_eq!(first(&person).as_deref(), Some("v18.20.1"), "{folder}");
        }
        write(&repo.join("docs/.nvmrc"), "22");
        assert_eq!(first(&person), None, "they do not agree");
    }
}
