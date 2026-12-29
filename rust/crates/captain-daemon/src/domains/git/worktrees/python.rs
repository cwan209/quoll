//! `pip install -e .` makes a Python environment run the code of the directory it was called in: the
//! person's checkout. An agent's tests in its worktree then ran that code, not what it wrote, and a
//! task whose work was broken passed its check (exploratory test, 12/27). Python looks into
//! `PYTHONPATH` first, so the same directories of the worktree go there.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::Worktrees;
use crate::domains::proc::{self, Spec};

const TIMEOUT: Duration = Duration::from_secs(10);
const MANIFESTS: [&str; 3] = ["pyproject.toml", "setup.py", "setup.cfg"];

/// Where this Python finds packages outside its own directories (`path`), and the projects
/// installed as they stand (`project`): some are found by a hook, not by a path.
const ASK: &str = r#"
import json, os, sys
from importlib.metadata import distributions
from urllib.parse import urlparse
from urllib.request import url2pathname
own = [os.path.realpath(p) + os.sep for p in (sys.prefix, sys.base_prefix)]
for p in sys.path:
    if os.path.isdir(p) and not any((os.path.realpath(p) + os.sep).startswith(o) for o in own):
        print("path", os.path.realpath(p))
for d in distributions():
    try:
        at = json.loads(d.read_text("direct_url.json") or "{}")
        if at.get("dir_info", {}).get("editable"):
            print("project", os.path.realpath(url2pathname(urlparse(at["url"]).path)))
    except Exception:
        pass
"#;

/// Turns the installs that point at one of the directories `argv[2:]` (one worktree, by each name it
/// has) to `argv[1]`, as `pip install -e` there would. Prints the packages it changed.
const MEND: &str = r#"
import json, os, sys
from importlib.metadata import distributions
from pathlib import Path
from urllib.parse import quote, unquote
to, olds = sys.argv[1], sys.argv[2:]
def turned(p, text, at):
    # A URL is percent-encoded (pip and uv differ in how much), code is escaped, a .pth is neither.
    if p.name == "direct_url.json":
        url = unquote(at["url"])
        for o in olds:
            url = url.replace("file://" + o, "file://" + to)
        return json.dumps({**at, "url": quote(url, safe="/:")})
    new = to
    if p.suffix == ".py":
        for c in "\\'\"":
            new = new.replace(c, "\\" + c)
    for o in olds:
        text = text.replace(o, new)
    return text
for d in distributions():
    try:
        at = json.loads(d.read_text("direct_url.json") or "{}")
        url = unquote(at.get("url", "")) + "/"
        if not at.get("dir_info", {}).get("editable"):
            continue
        if not any(url.startswith("file://" + o + "/") for o in olds):
            continue
        for f in d.files or []:
            p = Path(d.locate_file(f))
            known = p.suffix in (".pth", ".py") or p.name == "direct_url.json"
            if not known or not p.is_file():
                continue
            was = p.read_text()
            now = turned(p, was, at)
            if now != was:
                new = p.with_name(p.name + ".quoll")
                new.write_text(now)
                os.replace(new, p)
        print(d.metadata["Name"])
    except Exception as e:
        print(e, file=sys.stderr)
"#;

/// For a worker, where [`Worktrees::own_python`] had to do something.
pub const SHARED_PYTHON: &str = "The Python here is the person's, and runs this project from their own checkout (`pip install -e`). PYTHONPATH is set so that it takes the code of this worktree instead: leave it set. Install nothing into that environment, above all not this project. If you need other packages, make a `.venv` in this worktree.";

async fn python(script: &str, args: &[String], env: &BTreeMap<String, String>) -> Option<String> {
    // `-I`: not a word of a worktree's code runs for this.
    let mut all = vec!["-I".to_owned(), "-c".to_owned(), script.to_owned()];
    all.extend(args.iter().cloned());
    let out = proc::run(Spec {
        program: "python3",
        args: all,
        env: env.clone(),
        timeout: TIMEOUT,
        ..Spec::default()
    })
    .await;
    if out.code != 0 || !out.stderr.is_empty() {
        tracing::debug!(
            stderr = out.stderr,
            "Python did not say all about its packages"
        );
    }
    (out.code == 0).then_some(out.stdout)
}

/// The checkout of the repository with this git directory.
fn checkout_of(common: &Path) -> Option<&Path> {
    common.parent().filter(|_| common.ends_with(".git"))
}

/// Which worktrees, by name, a project was installed from.
fn installed_from(said: &str, worktrees: &Path) -> BTreeSet<PathBuf> {
    let projects = said.lines().filter_map(|l| l.strip_prefix("project "));
    projects
        .filter_map(|p| Path::new(p).strip_prefix(worktrees).ok()?.iter().next())
        .map(PathBuf::from)
        .collect()
}

fn has_manifest(dir: &Path) -> bool {
    let here = |d: &Path| MANIFESTS.iter().any(|m| d.join(m).is_file());
    let below = std::fs::read_dir(dir).into_iter().flatten().flatten();
    here(dir) || below.map(|e| e.path()).any(|d| here(&d))
}

/// `said` is what [`ASK`] printed. `inside` gives a directory's place within a checkout.
fn same_here(said: &str, path: &Path, inside: impl Fn(&Path) -> Option<PathBuf>) -> Vec<PathBuf> {
    let of = |kind: &str| -> Vec<PathBuf> {
        let named = said.lines().filter_map(|l| l.strip_prefix(kind));
        named.filter_map(|p| inside(Path::new(p.trim()))).collect()
    };
    let mut found = of("path ");
    for project in of("project ") {
        if !found.iter().any(|p| p.starts_with(&project)) {
            let src = project.join("src");
            let has_src = path.join(&src).is_dir();
            found.push(if has_src { src } else { project });
        }
    }
    let mut here: Vec<PathBuf> = Vec::new();
    for dir in found.iter().map(|p| path.join(p)) {
        if dir.is_dir() && !here.contains(&dir) {
            here.push(dir);
        }
    }
    here
}

impl Worktrees {
    /// An agent that ran `pip install -e .` in its worktree turned the person's environment to it:
    /// they ran the agent's code from then on, and nothing once the worktree was gone
    /// (exploratory test, 12/27). Such an install is the checkout's again.
    pub(super) async fn mend_python(&self, path: &Path, env: &BTreeMap<String, String>) {
        let Some(common) = self.common_dir(path).await.map(PathBuf::from) else {
            return;
        };
        let Some(checkout) = checkout_of(&common).filter(|c| has_manifest(c)) else {
            return;
        };
        let mut names = vec![checkout.display().to_string()];
        names.extend(path.canonicalize().ok().map(|p| p.display().to_string()));
        names.push(path.display().to_string());
        let mended = python(MEND, &names, env).await.unwrap_or_default();
        if !mended.is_empty() {
            let packages = mended.trim();
            tracing::warn!(path = %path.display(), packages, "the person's Python ran these from the worktree: turned back to the checkout");
        }
    }

    /// The `PYTHONPATH` for programs in the worktree at `path` that are started with `env`. `None`
    /// where Python runs no other checkout's code anyway.
    pub async fn own_python(&self, path: &Path, env: &BTreeMap<String, String>) -> Option<String> {
        if !has_manifest(path) {
            return None;
        }
        let common = PathBuf::from(self.common_dir(path).await?);
        let checkout = checkout_of(&common)?.canonicalize().ok()?;
        // An agent may have installed the project from its own worktree meanwhile.
        let worktrees = self.d.worktrees_dir.canonicalize().ok()?;
        let said = python(ASK, &[], env).await?;
        for theirs in installed_from(&said, &worktrees) {
            let theirs = self.d.worktrees_dir.join(theirs);
            self.mend_python(&theirs, env).await;
        }
        let inside = |dir: &Path| {
            if let Ok(rel) = dir.strip_prefix(&worktrees) {
                return Some(rel.components().skip(1).collect());
            }
            dir.strip_prefix(&checkout).ok().map(Path::to_path_buf)
        };
        let dirs = same_here(&said, path, inside);
        let joined = std::env::join_paths(&dirs).ok()?.into_string().ok()?;
        (!dirs.is_empty()).then_some(joined)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_directories_here() {
        let d = tempfile::tempdir().unwrap();
        for dir in ["src", "libs/a/src/a", "libs/b/b", "lib"] {
            std::fs::create_dir_all(d.path().join(dir)).unwrap();
        }
        let inside = |p: &Path| p.strip_prefix("/repo").ok().map(Path::to_path_buf);
        let here = |said: &str| -> Vec<String> {
            let all = same_here(said, d.path(), inside).into_iter();
            all.map(|p| p.strip_prefix(d.path()).unwrap().display().to_string())
                .collect()
        };
        assert_eq!(here("path /repo/src\nproject /repo\n"), ["src"]);
        assert_eq!(here("path /repo/lib\nproject /repo\n"), ["lib"]);
        // Found by a hook, so there is no path.
        assert_eq!(here("project /repo/libs/a\n"), ["libs/a/src"]);
        assert_eq!(here("project /repo/libs/b\n"), ["libs/b"]);
        assert_eq!(here("path /other/src\nproject /other\n"), [""; 0]);
        assert_eq!(here("path /repo/gone\n"), [""; 0]);
    }
}
