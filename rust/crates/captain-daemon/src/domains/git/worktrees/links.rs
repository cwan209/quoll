//! `npm link` and `npm install -g .` make a command of the person's whole machine run the folder
//! they were called in. After an agent did that in its worktree the person ran its unmerged code,
//! and once the worktree was gone the command was gone too (exploratory test, 12/28). The links that
//! lead into a worktree are turned to the person's checkout, as `mend_python` does for Python.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::Worktrees;
use crate::domains::proc::{self, Spec};

const TIMEOUT: Duration = Duration::from_secs(10);

fn entries(dir: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten();
    all.map(|e| e.path()).collect()
}

/// Where npm, pnpm, yarn 1 and bun keep the packages of the whole machine.
async fn global_places(env: &BTreeMap<String, String>) -> Vec<PathBuf> {
    let npm = proc::run(Spec {
        program: "npm",
        args: ["root", "-g"].map(str::to_owned).to_vec(),
        // Not in a worktree, whose `.npmrc` an agent can write.
        cwd: Some(Path::new("/")),
        env: env.clone(),
        timeout: TIMEOUT,
        ..Spec::default()
    })
    .await;
    let mut places = Vec::new();
    if npm.code == 0 && npm.stdout.starts_with('/') {
        places.push(PathBuf::from(npm.stdout.trim()));
    }
    let Some(home) = env.get("HOME").map(PathBuf::from) else {
        return places;
    };
    places.push(home.join(".config/yarn/link"));
    places.push(home.join(".bun/install/global/node_modules"));
    let pnpm = env.get("PNPM_HOME").map(PathBuf::from);
    let usual = ["Library/pnpm", ".local/share/pnpm"].map(|d| home.join(d));
    for at in pnpm.into_iter().chain(usual) {
        let versions = entries(&at.join("global")).into_iter();
        places.extend(versions.map(|v| v.join("node_modules")));
    }
    places
}

/// The packages in `place`, those with a scope (`@acme/tool`) too.
fn packages(place: &Path) -> Vec<PathBuf> {
    let scope = |p: &PathBuf| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with('@') && !p.is_symlink()
    };
    let (scopes, mut all): (Vec<_>, Vec<_>) = entries(place).into_iter().partition(scope);
    all.extend(scopes.iter().flat_map(|s| entries(s)));
    all
}

/// The place of `link`'s target below one of `olds`. The target need not be there any more.
fn inside(link: &Path, olds: &[PathBuf]) -> Option<PathBuf> {
    let to = std::fs::read_link(link).ok()?;
    // npm writes a relative path, from where the link really is.
    let from = link.parent()?.canonicalize().ok()?;
    let mut at = PathBuf::new();
    for part in from.join(to).components() {
        if part == std::path::Component::ParentDir {
            at.pop();
        } else {
            at.push(part);
        }
    }
    let below = |old: &PathBuf| at.strip_prefix(old).ok().map(Path::to_path_buf);
    olds.iter().find_map(below)
}

/// In one step, so that the command is there all the time.
fn turn(link: &Path, to: &Path) -> std::io::Result<()> {
    let mut name = link.file_name().unwrap_or_default().to_os_string();
    name.push(".quoll");
    let new = link.with_file_name(name);
    std::os::unix::fs::symlink(to, &new)?;
    std::fs::rename(&new, link).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// Turns the links in `places` that lead into `olds`, one worktree by each name it has.
fn turn_all(places: &[PathBuf], olds: &[PathBuf], checkout: &Path) -> Vec<String> {
    let mut turned = Vec::new();
    for link in places.iter().flat_map(|p| packages(p)) {
        let Some(rel) = inside(&link, olds) else {
            continue;
        };
        let to = checkout.join(rel);
        // A package that only the task has: there is nothing of the person's to run.
        if !to.join("package.json").is_file() {
            continue;
        }
        match turn(&link, &to) {
            Ok(()) => turned.push(link.display().to_string()),
            Err(e) => {
                tracing::warn!(link = %link.display(), error = %e, "a link into a worktree stays");
            }
        }
    }
    turned
}

impl Worktrees {
    pub(super) async fn mend_links(&self, path: &Path, env: &BTreeMap<String, String>) {
        let common = self.common_dir(path).await.map(PathBuf::from);
        let checkout = common.as_deref().filter(|c| c.ends_with(".git"));
        let Some(checkout) = checkout.and_then(Path::parent) else {
            return;
        };
        let args = ["ls-files", "--", ":(glob)**/package.json"];
        let has_packages = self.g(path, &args).await;
        if !self.is_owned(path) || !has_packages.is_ok_and(|f| !f.trim().is_empty()) {
            return;
        }
        let mut olds = vec![path.to_owned()];
        olds.extend(path.canonicalize());
        let turned = turn_all(&global_places(env).await, &olds, checkout);
        if !turned.is_empty() {
            tracing::warn!(path = %path.display(), links = turned.join(", "), "the person's global packages ran from the worktree: turned back to the checkout");
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn links_into_the_worktree_lead_to_the_checkout() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().canonicalize().unwrap();
        let (global, wt, repo) = (root.join("g/lib"), root.join("w/t_1"), root.join("repo"));
        for dir in [&global.join("@acme"), &wt.join("tools/cli"), &repo] {
            std::fs::create_dir_all(dir).unwrap();
        }
        for at in ["", "tools/cli"] {
            std::fs::create_dir_all(repo.join(at)).unwrap();
            std::fs::write(repo.join(at).join("package.json"), "{}").unwrap();
        }
        // As npm writes it, as pnpm does, and what is none of ours.
        symlink("../../w/t_1", global.join("app")).unwrap();
        symlink(wt.join("tools/cli"), global.join("@acme/cli")).unwrap();
        symlink(wt.join("only-here"), global.join("new")).unwrap();
        symlink(root.join("w/t_10"), global.join("other")).unwrap();

        let turned = turn_all(
            std::slice::from_ref(&global),
            std::slice::from_ref(&wt),
            &repo,
        );
        assert_eq!(turned.len(), 2, "{turned:?}");
        let to = |name: &str| std::fs::read_link(global.join(name)).unwrap();
        assert_eq!(to("app"), repo);
        assert_eq!(to("@acme/cli"), repo.join("tools/cli"));
        assert_eq!(to("new"), wt.join("only-here"));
        assert_eq!(to("other"), root.join("w/t_10"));
    }
}
