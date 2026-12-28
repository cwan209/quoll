//! Folders beside the person's checkout that the project is built from: `file:../lib` in a
//! `package.json`, `path = "../lib"` for Cargo and uv, `replace … => ../lib` for Go. Beside a
//! worktree there is no `../lib`, so every task of such a repository failed to install or to build
//! (exploratory test, 12/28). A link to the person's folder stands there now.

use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::Path;

use super::Worktrees;

/// Files that say what a project is built from.
const MANIFESTS: [&str; 24] = [
    "package.json",
    "pnpm-workspace.yaml",
    "tsconfig*.json",
    "jsconfig.json",
    "vite.config.*",
    "webpack.config.*",
    "Cargo.toml",
    "go.mod",
    "go.work",
    "pyproject.toml",
    "requirements*.txt",
    "*compose*.yml",
    "*compose*.yaml",
    "Makefile",
    "CMakeLists.txt",
    "*.csproj",
    "*.sln",
    "pom.xml",
    "build.gradle*",
    "settings.gradle*",
    "Package.swift",
    "pubspec.yaml",
    "Gemfile",
    "composer.json",
];
/// Names of the worktrees.
const TASK: &str = "t_";
/// One or more `../` and a name that is not hidden: `../.env` holds secrets, as in `include.rs`.
const UP: &str = r"(\.\./)+[A-Za-z0-9_@][A-Za-z0-9_@.-]*";

/// The names beside the repository in what `git grep -z` found: `<file>\0<path>` per line.
fn beside(found: &str) -> BTreeSet<String> {
    let name = |line: &str| {
        let (file, to) = line.split_once('\0')?;
        // As many steps up as lead out of the repository, and no further.
        let out = file.matches('/').count() + 1;
        (to.matches("../").count() == out).then(|| to.rsplit('/').next().map(str::to_owned))?
    };
    found.lines().filter_map(name).collect()
}

/// Makes `at` a link to `to`. One that leads nowhere is replaced, anything else stays.
fn link(to: &Path, at: &Path) -> std::io::Result<()> {
    if at.is_symlink() && !at.exists() {
        std::fs::remove_file(at)?;
    }
    match std::os::unix::fs::symlink(to, at) {
        // Another task may have been quicker.
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
        done => done,
    }
}

impl Worktrees {
    /// Links what the project at `path` takes from beside `repo`, the person's checkout. The names
    /// that stand beside `path` now.
    pub async fn neighbours(&self, path: &Path, repo: &Path) -> Vec<String> {
        // Only a worktree's own surroundings are Quoll's to furnish.
        let (Some(theirs), true) = (repo.parent(), self.is_owned(path)) else {
            return Vec::new();
        };
        let globs = MANIFESTS.map(|m| format!(":(glob)**/{m}"));
        let mut args = vec!["grep", "-IozE", "-e", UP, "--"];
        args.extend(globs.iter().map(String::as_str));
        let mut out = Vec::new();
        for name in beside(&self.raw(path, &args).await.stdout) {
            let to = theirs.join(&name);
            // `../app` in the project `app` is the project itself.
            if name.starts_with(TASK) || to == repo || !to.exists() {
                continue;
            }
            let at = self.d.worktrees_dir.join(&name);
            if let Err(e) = link(&to, &at) {
                tracing::warn!(name, error = %e, "no link to a folder beside the checkout");
            }
            if at.is_symlink() && at.canonicalize().ok() == to.canonicalize().ok() {
                out.push(name);
            } else {
                tracing::warn!(name, "beside the worktrees is another folder of this name");
            }
        }
        out
    }
}

/// What an agent is told about them.
#[must_use]
pub fn about_neighbours(names: &[String]) -> Option<String> {
    let names: Vec<_> = names.iter().map(|n| format!("`../{n}`")).collect();
    (!names.is_empty()).then(|| {
        format!(
            "This project is built from folders beside it: {}. Here each is a link to the person's own folder. Read and use them, but change nothing in them: they are not part of your branch, and the person works there. If one has to change for your task, ask with `capi ask create`.",
            names.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::fs::{create_dir_all, read_to_string, write};

    use serde_json::json;

    use super::super::tests::fx;
    use super::*;
    use crate::testkit::{commit_file, create};

    #[test]
    fn only_what_is_right_beside_the_repository() {
        let found = "package.json\0../lib\nweb/package.json\0../lib2\nweb/package.json\0../../ui\n\
                     a/b/go.mod\0../../../go-lib\nCargo.toml\0../../far\n";
        let names: Vec<String> = beside(found).into_iter().collect();
        assert_eq!(names, ["go-lib", "lib", "ui"]);
    }

    #[tokio::test]
    async fn a_worktree_has_what_the_checkout_has_beside_it() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        for d in ["lib", "other", "conf"] {
            create_dir_all(f.tmp.path().join(d)).unwrap();
        }
        write(f.tmp.path().join("lib/i.js"), "1").unwrap();
        write(f.tmp.path().join(".env"), "KEY=1").unwrap();
        let deps =
            r#"{"dependencies":{"lib":"file:../lib","gone":"file:../gone"},"x":"../.env ../ws/a"}"#;
        commit_file(&ws, "package.json", deps);
        commit_file(&ws, "notes.md", "see ../other");
        let t = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        let p = Path::new(&w.path);
        assert_eq!(read_to_string(p.join("../lib/i.js")).unwrap(), "1");
        for not in ["other", "gone", ".env", "ws"] {
            assert!(!p.join("..").join(not).is_symlink(), "{not}");
        }
        assert_eq!(f.wt.orphans().unwrap(), Vec::<String>::new());

        // The person moved theirs, and it is back at the next start of an agent.
        std::fs::remove_file(p.join("../lib")).unwrap();
        std::os::unix::fs::symlink("/nowhere", p.join("../lib")).unwrap();
        assert_eq!(f.wt.neighbours(p, &ws).await, ["lib"]);
        assert!(p.join("../lib/i.js").exists());
        // Another repository's `../lib` is not passed off as this one's.
        std::fs::remove_file(p.join("../lib")).unwrap();
        std::os::unix::fs::symlink(f.tmp.path().join("other"), p.join("../lib")).unwrap();
        assert!(f.wt.neighbours(p, &ws).await.is_empty());
    }
}
