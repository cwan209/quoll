//! Making a new worktree usable for the repository's own checks (dogfood #346): a JavaScript
//! worktree had no `node_modules` and no husky hooks, so the worker ran `pnpm install` outside its
//! sandbox (a card for the person each time) and commits skipped pre-commit.
//!
//! The daemon runs outside the sandbox and agents can write every worktree, so what it runs here
//! must not execute anything an agent wrote (§22.5):
//! - commands the person put in config.json (`setup.repos`) run as written, like verify.commands;
//! - otherwise the lockfile's package manager installs, at the top or, with nothing there, in each
//!   folder that has a lockfile of its own. Where agents work in a sandbox: with lifecycle scripts off,
//!   and only when the files that steer an install are the same as on the default branch (so they are
//!   the person's). Any change there and the worker installs inside its sandbox instead;
//! - a gitignored hooks directory (husky's `.husky/_`, made by an install script) is copied from
//!   the person's own checkout, which runs nothing.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use captain_core::domains::tasks::LogParams;
use captain_protocol::CaptainError;

use super::Worktrees;
use super::named_tokens::put;
use crate::domains::git::land::quoted;
use crate::domains::proc::{self, Output, Spec};

/// What config.json says about preparing worktrees, read at each new worktree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetupPlan {
    /// The person's own commands for this repository: they replace the automatic install.
    pub commands: Option<Vec<String>>,
    /// `setup.auto: false` turns the automatic install off.
    pub auto: bool,
    /// What agents wrote may run outside a sandbox: their own commands and the checks do too.
    pub free: bool,
}

pub type SetupOf = Arc<dyn Fn(&Path) -> SetupPlan + Send + Sync>;

const TIMEOUT: Duration = Duration::from_secs(600);
/// For the same packages once more without their scripts: what was fetched is in the cache.
const TIMEOUT_WITHOUT: Duration = Duration::from_secs(180);
const TAIL: usize = 1500;
const YARN_1: &str = "yarn install --frozen-lockfile";
/// How long what a command left running may keep its output open.
const LINGER: Duration = Duration::from_secs(2);

/// Files and directories whose content decides what an install runs or fetches.
const STEERING: [&str; 14] = [
    "package.json",
    "pnpm-lock.yaml",
    "pnpm-workspace.yaml",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
    "bunfig.toml",
    ".npmrc",
    ".pnpmfile.cjs",
    ".yarnrc",
    ".yarnrc.yml",
    ".yarn",
];

pub(super) const LOCKFILES: [&str; 6] = [
    "pnpm-lock.yaml",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
];

/// The install for the lockfile in `dir`; `None` for no JS project. With `scripts` those of the
/// packages and the project run: without them Prisma had no client, better-sqlite3 and bcrypt no
/// binary, and a tree's own worktree, which has no agent, failed its check for good (exploratory test
/// with the real ones, 12/28). One that fails is no reason to have no packages at all.
#[must_use]
pub fn auto_install(dir: &Path, scripts: bool) -> Option<String> {
    let has = |f: &str| dir.join(f).exists();
    if !has("package.json") {
        return None;
    }
    let (install, off) = if has("pnpm-lock.yaml") {
        (
            "pnpm install --frozen-lockfile --prefer-offline",
            "--ignore-scripts",
        )
    } else if has("package-lock.json") || has("npm-shrinkwrap.json") {
        (
            "npm ci --prefer-offline --no-audit --no-fund",
            "--ignore-scripts",
        )
    } else if has("yarn.lock") && has(".yarnrc.yml") {
        ("yarn install --immutable", "--mode=skip-build")
    } else if has("yarn.lock") {
        (
            "yarn install --frozen-lockfile --prefer-offline",
            "--ignore-scripts",
        )
    } else if has("bun.lock") || has("bun.lockb") {
        ("bun install --frozen-lockfile", "--ignore-scripts")
    } else {
        return None;
    };
    let without = format!("{install} {off}");
    Some(if scripts {
        format!("{install} || {without}")
    } else {
        without
    })
}

/// An install in one folder of a worktree.
pub(super) struct Install {
    /// Empty for the top.
    pub folder: String,
    pub command: String,
}

/// More folders than this with a lockfile of their own is a collection, not one product.
const MAX_FOLDERS: usize = 4;
/// Folders whose packages belong to somebody else, or are not there to be run.
const NOT_OURS: [&str; 10] = [
    "node_modules",
    "vendor",
    "third_party",
    "examples",
    "example",
    "fixtures",
    "__fixtures__",
    "testdata",
    "templates",
    "template",
];

/// The folders with a lockfile of their own among the tracked `lockfiles` of a repository that has
/// none at its top (`frontend/` beside a server), outermost first: what is below one is its own.
fn folders_with_a_lockfile<'a>(lockfiles: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut all: Vec<&str> = lockfiles
        .filter_map(|f| Some(f.rsplit_once('/')?.0))
        .filter(|d| !d.split('/').any(|part| NOT_OURS.contains(&part)))
        .collect();
    all.sort_unstable();
    let mut out: Vec<&str> = Vec::new();
    for d in all {
        let inside = |top: &&str| Path::new(d).starts_with(top);
        if !out.iter().any(inside) {
            out.push(d);
        }
    }
    out
}

/// A changed path that steers an install, at any depth (workspaces have their own package.json).
#[must_use]
pub fn steers_install(path: &str) -> bool {
    path.split('/').any(|part| STEERING.contains(&part))
}

fn env() -> BTreeMap<String, String> {
    let mut env: BTreeMap<String, String> = proc::host_env()
        .into_iter()
        .filter(|(k, _)| !k.starts_with("GIT_"))
        .collect();
    env.extend(install_env());
    env
}

/// No prompt can be answered here: corepack's download question, pnpm's TTY checks. And the git hooks
/// are the person's to set up: a project's scripts would do it for their checkout too.
#[must_use]
pub fn install_env() -> [(String, String); 4] {
    [
        ("CI", "1"),
        ("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0"),
        ("HUSKY", "0"),
        ("SKIP_INSTALL_SIMPLE_GIT_HOOKS", "1"),
    ]
    .map(|(k, v)| (k.into(), v.into()))
}

fn limit() -> Duration {
    let s = std::env::var("CAPTAIN_SETUP_TIMEOUT_S").ok();
    s.and_then(|s| s.parse().ok())
        .map_or(TIMEOUT, Duration::from_secs)
}

impl Worktrees {
    /// Called once for each worktree the daemon creates; never fails the worktree, it reports.
    pub(super) async fn prepare(&self, task_id: &str, path: &Path, repo: &Path, base_sha: &str) {
        let mut notes = Vec::new();
        if let Some(common) = self.common_dir(repo).await {
            match super::exclude::add_cache_excludes(Path::new(&common)) {
                Ok(true) => tracing::info!(task_id, common, "cache excludes written"),
                Ok(false) => {}
                Err(e) => tracing::warn!(task_id, common, error = %e, "cache excludes not written"),
            }
        }
        if let Some(n) = self.copy_hooks(path, repo).await {
            notes.push(n);
        }
        if let Some(n) = self.fill_submodules(path, repo).await {
            notes.push(n);
        }
        self.neighbours(path, repo).await;
        // First: an install may need an ignored `.npmrc`.
        if let Some(n) = self.copy_included(path, repo).await.unwrap_or_else(Some) {
            notes.push(n);
        }
        let plan = self.setup_plan(repo);
        if plan.commands.is_none()
            && plan.auto
            && let Some(n) = self.environments(path, repo).await
        {
            notes.push(n);
        }
        if let Some(n) = self.install(task_id, path, repo, base_sha, &plan).await {
            notes.push(n);
        }
        self.setup_done(path);
        if notes.is_empty() {
            return;
        }
        let p = LogParams {
            id: task_id.to_owned(),
            kind: "note".into(),
            text: format!("Worktree setup: {}", notes.join(" ")),
        };
        if let Err(e) = self
            .store()
            .command_as("system", |c, ctx| c.task_log(ctx, &p))
        {
            tracing::warn!(task_id, error = %e, "worktree setup note not logged");
        }
    }

    /// A file that steers an install and that this task tree changed. Counted from where `base` left
    /// the default branch, the person's or origin's: compared with that branch as it is now, a
    /// `package.json` that others merged since was called the tree's, and nothing was installed
    /// (exploratory HS158, 12/24).
    pub(super) async fn steered_by_tree(
        &self,
        repo: &Path,
        base: &str,
    ) -> Result<Option<String>, CaptainError> {
        let name = self.default_branch(repo).await;
        let mut from = vec![self.default_ref(repo).await];
        if self.on_origin(repo, &name).await {
            from.push(self.remote_ref(repo, &name).await);
        }
        let mut out = Ok(None);
        for default in from {
            let range = format!("{default}...{base}");
            out = self
                .g(repo, &["diff", "--name-only", &range, "--"])
                .await
                .map(|d| d.lines().find(|l| steers_install(l)).map(str::to_owned));
            if matches!(out, Ok(None)) {
                break;
            }
        }
        out
    }

    pub(super) fn setup_plan(&self, repo: &Path) -> SetupPlan {
        self.setup.get().map_or(
            SetupPlan {
                commands: None,
                auto: true,
                free: false,
            },
            |f| f(repo),
        )
    }

    /// The installs of a worktree: at its top, or else in its folders. A tree's own worktree has no
    /// worker that would do it: with the web part in a folder, the finished tree failed its check
    /// with "vitest: not found" (exploratory test 12/27).
    pub(super) async fn auto_installs(&self, path: &Path, scripts: bool) -> Vec<Install> {
        if let Some(command) = auto_install(path, scripts) {
            return vec![Install {
                folder: String::new(),
                command,
            }];
        }
        let mut args = vec!["ls-files", "-z", "--"];
        let globs: Vec<String> = LOCKFILES.iter().map(|f| format!(":(glob)**/{f}")).collect();
        args.extend(globs.iter().map(String::as_str));
        let Ok(tracked) = self.g(path, &args).await else {
            return Vec::new();
        };
        let folders = folders_with_a_lockfile(tracked.split('\0'));
        if folders.len() > MAX_FOLDERS {
            tracing::info!(n = folders.len(), "too many folders to install in");
            return Vec::new();
        }
        let install = |d: &str| {
            let cmd = auto_install(&path.join(d), scripts)?;
            Some(Install {
                folder: d.to_owned(),
                command: format!("cd {} && {{ {cmd}; }}", quoted(Path::new(d))),
            })
        };
        folders.into_iter().filter_map(install).collect()
    }

    async fn install(
        &self,
        task_id: &str,
        path: &Path,
        repo: &Path,
        base: &str,
        plan: &SetupPlan,
    ) -> Option<String> {
        let scripts = plan.free && !self.endless.in_repo(repo);
        let commands: Vec<String> = if let Some(cmds) = &plan.commands {
            cmds.clone()
        } else {
            if !plan.auto {
                return None;
            }
            let all = self.auto_installs(path, scripts).await.into_iter();
            let cmds: Vec<String> = all.map(|i| i.command).collect();
            if cmds.is_empty() {
                return None;
            }
            if !plan.free
                && let Some(f) = self.steered_by_tree(repo, base).await.ok()?
            {
                return Some(format!(
                    "dependencies not installed: {f} differs from the default branch (this task tree changed it), and Quoll installs only what the person's own branch sets up; the worker installs them itself (`{}`).",
                    cmds.join("`, `")
                ));
            }
            cmds
        };
        // Yarn 1 breaks when another one fills the same cache: of three at once, all failed.
        let alone = plan.commands.is_none() && commands.iter().any(|c| c.contains(YARN_1));
        let first = commands.first().map_or("", String::as_str);
        let shown = self.store().sets_up(task_id, path, first);
        let mut done = Vec::new();
        for (i, c) in commands.into_iter().enumerate() {
            shown.at(&c);
            let started = Instant::now();
            let mut out = self.run_setup(path, &c, limit(), alone).await;
            if out.timed_out && scripts && plan.commands.is_none() {
                // Scripts that never end took their own fallback with them.
                let without = self.auto_installs(path, false).await.into_iter().nth(i);
                if let Some(Install { command, .. }) = without {
                    shown.at(&command);
                    out = self.run_setup(path, &command, TIMEOUT_WITHOUT, alone).await;
                    if out.code == 0 && !out.timed_out {
                        self.endless.note(repo);
                        done.push(format!(
                            "`{command}`, because `{c}` did not end within {} s: what install scripts make (a generated client, a compiled package) is missing",
                            limit().as_secs()
                        ));
                        continue;
                    }
                }
            }
            if out.code != 0 || out.timed_out {
                let why = if out.timed_out {
                    "timed out".to_owned()
                } else {
                    format!("exit {}", out.code)
                };
                if plan.commands.is_some() {
                    self.note_failed_setup(path);
                }
                return Some(format!(
                    "`{c}` failed ({why}):\n{}\n{}",
                    out.stdout.trim(),
                    out.stderr.trim()
                ));
            }
            let left = if out.left_running {
                "; it left something running, which was stopped: a server that shall stay needs its output sent elsewhere, `>/dev/null 2>&1 &`"
            } else {
                ""
            };
            done.push(format!("`{c}` ({} s{left})", started.elapsed().as_secs()));
        }
        Some(format!("ran {}.", done.join(", ")))
    }

    async fn run_setup(&self, path: &Path, c: &str, limit: Duration, alone: bool) -> Output {
        let run = || self.set_up(path, c, limit);
        // Nobody waits ten minutes twice.
        let ok = |o: &Output| o.code == 0 || o.timed_out;
        if alone {
            self.installing.alone(run()).await
        } else {
            self.installing.or_alone(run, ok).await
        }
    }

    async fn set_up(&self, path: &Path, command: &str, timeout: Duration) -> Output {
        if self.is_going(path) {
            return Output {
                code: 1,
                stderr: "the worktree is being removed".to_owned(),
                stdout: String::new(),
                timed_out: false,
                left_running: false,
            };
        }
        let (tell, pid) = tokio::sync::watch::channel(0);
        let mut env = env();
        let own = self.own_places(path, &env).await;
        put(&mut env, own);
        let run = proc::run(Spec {
            program: "sh",
            args: vec!["-c".into(), format!("exec 2>&1; {command}")],
            cwd: Some(path),
            env,
            stdin: None,
            timeout,
            tail: TAIL,
            // A server among them (`redis-server &`) kept the task from starting for all of it.
            linger: Some(LINGER),
            pid: Some(&tell),
            ..Spec::default()
        });
        self.noted(path, pid, run).await
    }

    /// husky points `core.hooksPath` at `.husky/_`, which its install script makes and git
    /// ignores: a new worktree has the setting but not the directory, so no hook ever ran.
    async fn copy_hooks(&self, path: &Path, repo: &Path) -> Option<String> {
        // --local: the daemon's own `-c core.hooksPath=/dev/null` would answer otherwise.
        let out = self
            .raw(repo, &["config", "--local", "--get", "core.hooksPath"])
            .await;
        let rel = out.stdout.trim();
        if out.code != 0 || rel.is_empty() || rel.starts_with('/') || rel.contains("..") {
            return None;
        }
        let from = repo.join(rel);
        let to = path.join(rel);
        if !from.is_dir() || to.exists() {
            return None;
        }
        let n = match copy_dir(&from, &to) {
            Ok(n) => n,
            Err(e) => return Some(format!("could not copy the hooks in `{rel}`: {e}.")),
        };
        // Copied files must never end up in a commit: husky's own `_/.gitignore` (`*`) keeps them
        // out; a hooks directory that would show up in git status is taken away again.
        let status = self
            .raw(
                path,
                &["status", "--porcelain", "--untracked-files=all", "--", rel],
            )
            .await;
        if status.code != 0 || !status.stdout.trim().is_empty() {
            let _ = std::fs::remove_dir_all(&to);
            return None;
        }
        Some(format!(
            "copied {n} hook files of `{rel}` from {}.",
            repo.display()
        ))
    }
}

/// Regular files only, modes kept; links are skipped, so nothing points out of the worktree.
fn copy_dir(from: &Path, to: &Path) -> std::io::Result<usize> {
    std::fs::create_dir_all(to)?;
    let mut n = 0;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let ty = e.file_type()?;
        let dst = to.join(e.file_name());
        if ty.is_dir() {
            n += copy_dir(&e.path(), &dst)?;
        } else if ty.is_file() {
            std::fs::copy(e.path(), &dst)?;
            n += 1;
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lockfile_picks_the_installer() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(auto_install(d.path(), true), None);
        std::fs::write(d.path().join("package.json"), "{}").unwrap();
        assert_eq!(
            auto_install(d.path(), true),
            None,
            "no lockfile, nothing frozen to install"
        );
        std::fs::write(d.path().join("pnpm-lock.yaml"), "").unwrap();
        let off = "pnpm install --frozen-lockfile --prefer-offline --ignore-scripts";
        assert_eq!(auto_install(d.path(), false).unwrap(), off);
        let on = "pnpm install --frozen-lockfile --prefer-offline";
        let either = format!("{on} || {off}");
        assert_eq!(auto_install(d.path(), true).unwrap(), either);
    }

    #[test]
    fn folders_of_their_own_outermost_first() {
        let of = |files: &[&'static str]| folders_with_a_lockfile(files.iter().copied());
        assert_eq!(
            of(&[
                "web/yarn.lock",
                "web/package-lock.json",
                "web/docs/yarn.lock",
                "web-admin/yarn.lock",
                "tools/fixtures/a/yarn.lock",
                "",
            ]),
            ["web", "web-admin"]
        );
        assert!(of(&["yarn.lock", "examples/a/yarn.lock"]).is_empty());
    }

    #[test]
    fn steering_files_at_any_depth() {
        for p in [
            "package.json",
            "packages/a/package.json",
            ".npmrc",
            ".yarn/plugins/x.cjs",
        ] {
            assert!(steers_install(p), "{p}");
        }
        for p in ["src/index.ts", "README.md", "docs/package.json.md"] {
            assert!(!steers_install(p), "{p}");
        }
    }
}
