//! A Python project's `.venv` is ignored, so a new worktree had none: every agent made one and
//! installed everything again, and a tree's own worktree, which has no agent, failed its check with
//! "`.venv/bin/python`: not found" (exploratory test, 12/28). The worktree gets an environment of its
//! own that also looks into the person's: nothing is fetched, and what is installed here stays here.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use captain_protocol::CaptainError;

use super::Worktrees;
use crate::domains::git::land::quoted;
use crate::domains::proc::{self, Spec};

const TIMEOUT: Duration = Duration::from_secs(60);
const NAMES: [&str; 3] = [".venv", "venv", "env"];
/// Files that tell of a Python project in their folder.
const PROJECTS: [&str; 5] = [
    "pyproject.toml",
    "setup.py",
    "Pipfile",
    "requirements.txt",
    "requirements",
];
/// More than these is a collection of projects, not one product.
const MOST: usize = 8;

/// Run by the person's own environment: `argv[1:]` = theirs, the new one, their checkout, the worktree.
///
/// Projects installed as they stand (`pip install -e`) come from the worktree, so its directories go
/// before theirs.
const MAKE: &str = r##"
import json, os, re, stat, sys, sysconfig, venv
from importlib.metadata import distributions
from urllib.parse import urlparse
from urllib.request import url2pathname
theirs, new, checkout, here = sys.argv[1:]
venv.EnvBuilder(symlinks=True, with_pip=False).create(new)
with open(os.path.join(new, ".gitignore"), "w") as f:
    f.write("*\n")
packages = list(dict.fromkeys(sysconfig.get_path(k) for k in ("purelib", "platlib")))
real = os.path.realpath(checkout)
def same_here(p):
    p = os.path.realpath(p)
    if p != real and not p.startswith(real + os.sep):
        return None
    if p.startswith(os.path.realpath(theirs) + os.sep):
        return None
    return os.path.normpath(os.path.join(here, os.path.relpath(p, real)))
own = [same_here(p) for p in sys.path if p]
for d in distributions():
    try:
        at = json.loads(d.read_text("direct_url.json") or "{}")
        if at.get("dir_info", {}).get("editable"):
            p = same_here(url2pathname(urlparse(at["url"]).path))
            if p and not any(o and (o + os.sep).startswith(p + os.sep) for o in own):
                own.append(os.path.join(p, "src") if os.path.isdir(os.path.join(p, "src")) else p)
    except Exception:
        pass
own = list(dict.fromkeys(p for p in own if p))
bin = os.path.join(new, "bin")
python = os.fsencode(os.path.join(bin, "python"))
for name in os.listdir(os.path.join(theirs, "bin")):
    src, dst = os.path.join(theirs, "bin", name), os.path.join(bin, name)
    if os.path.lexists(dst) or name.lower().startswith(("python", "activate")) or not os.path.isfile(src):
        continue
    with open(src, "rb") as f:
        text = f.read()
    if not text.startswith(b"#!"):
        os.symlink(src, dst)
        continue
    # `#!<python>`, or where that is too long for a kernel, a line for sh that starts it.
    lines = text.split(b"\n", 3)
    if lines[0] == b"#!/bin/sh" and len(lines) == 4 and lines[1].startswith(b"'''exec' "):
        body = lines[3]
    elif re.match(rb"#!\s*/.*/python[0-9.]*(\s|$)", lines[0]):
        body = text.partition(b"\n")[2]
    else:
        body = None
    # Whatever name the person's environment has there: left as it is, it runs their checkout's code.
    if body is not None:
        text = b"#!/bin/sh\n'''exec' \"" + python + b"\" \"$0\" \"$@\"\n' '''\n" + body
    with open(dst, "wb") as f:
        f.write(text)
    os.chmod(dst, stat.S_IMODE(os.stat(src).st_mode))
lib = os.path.relpath(packages[0], sys.prefix)
with open(os.path.join(new, lib, "quoll.pth"), "w") as f:
    f.write("import sys; sys.path[len(sys.path):] = %r\n" % own)
    for p in packages:
        f.write("import site; site.addsitedir(%r)\n" % p)
"##;

/// Written into each environment made here.
const OURS: &str = "quoll-made";

/// In an environment that is being made: a daemon that stopped meanwhile left half of one.
const UNFINISHED: &str = "quoll-unfinished";

fn is_env(dir: &Path) -> bool {
    dir.join("pyvenv.cfg").is_file() && dir.join("bin/python").exists()
}

/// The folders of the Python projects among the tracked files `ls`.
fn projects(ls: &str) -> BTreeSet<&str> {
    ls.split('\0')
        .filter(|f| !f.is_empty())
        .map(|f| {
            let (dir, name) = f.rsplit_once('/').unwrap_or(("", f));
            // `requirements/dev.txt` is the project above it.
            if PROJECTS.contains(&name) {
                dir
            } else {
                dir.rsplit_once('/').map_or("", |(above, _)| above)
            }
        })
        .collect()
}

fn envs_in(dir: &str) -> [PathBuf; 3] {
    NAMES.map(|n| Path::new(dir).join(n))
}

fn is_txt(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "txt")
}

/// Whether a file at `path` names Python packages.
fn names_packages(path: &str) -> bool {
    const NAMES: [&str; 7] = [
        "pyproject.toml",
        "uv.lock",
        "poetry.lock",
        "Pipfile",
        "Pipfile.lock",
        "setup.py",
        "setup.cfg",
    ];
    let name = path.rsplit('/').next().unwrap_or_default();
    NAMES.contains(&name) || (path.contains("requirements") && is_txt(Path::new(name)))
}

/// Whether `file` in `dir` is of a project that can be installed: many `pyproject.toml` only hold
/// the settings of tools.
fn is_package(dir: &Path, file: &Path) -> bool {
    let text = || std::fs::read_to_string(dir.join(file)).unwrap_or_default();
    match file.to_str() {
        Some("setup.py" | "setup.cfg") => dir.join("setup.py").is_file(),
        Some("pyproject.toml") => text().lines().any(|l| l.trim() == "[project]"),
        _ => false,
    }
}

/// The command that installs what the project in `dir` wants into its environment `env`. `changed`:
/// its files that name dependencies and changed.
fn install(dir: &Path, env: &Path, changed: &[&Path]) -> Option<String> {
    changed.first()?;
    let has = |f: &str| dir.join(f).is_file();
    let name = env.file_name()?.to_str()?;
    // These find `.venv` by themselves, and no other.
    if name == ".venv" {
        let known = [
            ("uv.lock", "uv sync --frozen"),
            ("poetry.lock", "poetry install --no-interaction"),
            ("Pipfile.lock", "pipenv sync --dev"),
        ];
        if let Some((_, command)) = known.iter().find(|(lock, _)| has(lock)) {
            return Some((*command).to_owned());
        }
    }
    let mut what: Vec<String> = changed
        .iter()
        .filter(|f| is_txt(f))
        .map(|f| format!("-r {}", quoted(f)))
        .collect();
    if changed.iter().any(|f| is_package(dir, f)) {
        what.push("-e .".to_owned());
    }
    what.first()?;
    let what = what.join(" ");
    // An environment made by uv has no pip.
    Some(if dir.join(name).join("bin/pip").exists() {
        format!("{name}/bin/python -m pip install {what}")
    } else {
        format!("uv pip install --python {name}/bin/python {what}")
    })
}

impl Worktrees {
    async fn tracked_projects(&self, path: &Path) -> Result<String, CaptainError> {
        let globs = PROJECTS.map(|f| match f {
            "requirements" => format!(":(glob)**/{f}/*.txt"),
            _ => format!(":(glob)**/{f}"),
        });
        let mut args = vec!["ls-files", "-z", "--"];
        args.extend(globs.iter().map(String::as_str));
        self.g(path, &args).await
    }

    /// An environment in the worktree at `path` for each that the person has in `repo`.
    pub(super) async fn environments(&self, path: &Path, repo: &Path) -> Option<String> {
        let tracked = self.tracked_projects(path).await.ok()?;
        let mut wanted: Vec<PathBuf> = projects(&tracked)
            .into_iter()
            .flat_map(envs_in)
            .filter(|env| is_env(&repo.join(env)))
            .filter(|env| !path.join(env).exists() || path.join(env).join(UNFINISHED).exists())
            .collect();
        wanted.truncate(MOST);
        let mut said = Vec::new();
        for env in wanted {
            let shown = env.display();
            said.push(match make(&repo.join(&env), &path.join(&env), repo, path).await {
                Ok(()) => format!(
                    "made `{shown}`: it has the packages of the one in {}, and what is installed into it stays in this worktree.",
                    repo.display()
                ),
                Err(e) => format!("could not make `{shown}`: {e}"),
            });
        }
        (!said.is_empty()).then(|| said.join(" "))
    }

    /// The installs of the environments made here ([`make`]) whose project's dependencies changed
    /// since `since`: what a subtask installed went into its own.
    pub(super) async fn environment_installs(&self, path: &Path, since: &str) -> Vec<String> {
        let args = ["diff", "--name-only", "-z", since, "HEAD", "--"];
        let changed = self.g(path, &args).await.unwrap_or_default();
        let changed: Vec<&str> = changed.split('\0').filter(|f| names_packages(f)).collect();
        let Ok(tracked) = self.tracked_projects(path).await else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for env in projects(&tracked).into_iter().flat_map(envs_in) {
            if !path.join(&env).join(OURS).is_file() {
                continue;
            }
            let dir = env.parent().unwrap_or(Path::new(""));
            let here: Vec<&Path> = changed
                .iter()
                .filter_map(|f| Path::new(f).strip_prefix(dir).ok())
                .filter(|f| path.join(dir).join(f).is_file())
                .collect();
            if let Some(command) = install(&path.join(dir), &env, &here) {
                out.push(if dir.as_os_str().is_empty() {
                    command
                } else {
                    format!("cd {} && {command}", quoted(dir))
                });
            }
        }
        out
    }
}

async fn make(theirs: &Path, new: &Path, repo: &Path, path: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| e.to_string();
    let _ = std::fs::remove_dir_all(new);
    std::fs::create_dir_all(new).map_err(failed)?;
    std::fs::write(new.join(UNFINISHED), "").map_err(failed)?;
    // `-I`: not a word of a worktree's code runs for this.
    let mut args = vec!["-I".to_owned(), "-c".to_owned(), MAKE.to_owned()];
    args.extend([theirs, new, repo, path].map(|p| p.display().to_string()));
    let python = theirs.join("bin/python").display().to_string();
    let out = proc::run(Spec {
        program: &python,
        args,
        env: proc::host_env(),
        timeout: TIMEOUT,
        ..Spec::default()
    })
    .await;
    if out.code == 0 {
        std::fs::write(new.join(OURS), "").map_err(failed)?;
        return std::fs::remove_file(new.join(UNFINISHED)).map_err(failed);
    }
    // An agent makes its own where there is none, and would trip over half of one.
    std::fs::remove_dir_all(new).map_err(failed)?;
    Err(out.stderr.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_requirements_folder_belongs_to_the_project_above() {
        let ls = "requirements.txt\0api/pyproject.toml\0api/requirements/dev.txt\0a/b/setup.py\0requirements/x.txt\0";
        let got: Vec<&str> = projects(ls).into_iter().collect();
        assert_eq!(got, ["", "a/b", "api"]);
    }
}
