//! `pip install -e .` makes a Python environment run the code of the directory it was called in: the
//! person's checkout. An agent's tests in its worktree then ran that code, not what it wrote, and a
//! task whose work was broken passed its check (exploratory test, 12/27). Python looks into
//! `PYTHONPATH` first, so the same directories of the worktree go there.

use std::collections::BTreeMap;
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

/// For a worker, where [`Worktrees::own_python`] had to do something.
pub const SHARED_PYTHON: &str = "The Python here is the person's, and runs this project from their own checkout (`pip install -e`). PYTHONPATH is set so that it takes the code of this worktree instead: leave it set. Install nothing into that environment, above all not this project. If you need other packages, make a `.venv` in this worktree.";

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
    /// The `PYTHONPATH` for programs in the worktree at `path` that are started with `env`. `None`
    /// where Python runs no other checkout's code anyway.
    pub async fn own_python(&self, path: &Path, env: &BTreeMap<String, String>) -> Option<String> {
        if !has_manifest(path) {
            return None;
        }
        let common = PathBuf::from(self.common_dir(path).await?);
        let checkout = common.parent().filter(|_| common.ends_with(".git"))?;
        let checkout = checkout.canonicalize().ok()?;
        // An agent may have installed the project from its own worktree meanwhile.
        let worktrees = self.d.worktrees_dir.canonicalize().ok()?;
        let asked = proc::run(Spec {
            program: "python3",
            // Not a word of the worktree's code runs for this.
            args: vec!["-I".into(), "-c".into(), ASK.into()],
            env: env.clone(),
            timeout: TIMEOUT,
            ..Spec::default()
        });
        let out = asked.await;
        if out.code != 0 {
            tracing::debug!(
                stderr = out.stderr,
                "could not ask Python where it finds packages"
            );
            return None;
        }
        let inside = |dir: &Path| {
            if let Ok(rel) = dir.strip_prefix(&worktrees) {
                return Some(rel.components().skip(1).collect());
            }
            dir.strip_prefix(&checkout).ok().map(Path::to_path_buf)
        };
        let dirs = same_here(&out.stdout, path, inside);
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
