//! `setup.get` and `setup.choose`: what someone who opens Quoll for the first time still has to do,
//! on one page (Luke 1/2: Quoll is for colleagues too). Until then the folder of the repositories was
//! set only by `install.sh --workspace`; without it the chat asked to trust `/`, the whole disk.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use captain_core::domains::runs::RunListParams;
use captain_protocol::{CaptainError, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::agents::{ProgramState, state, states};
use super::git::repo_guard::in_home;
use super::git::worktrees::repos_under;
use super::proc::{NOT_STARTED, Spec, run};
use super::programs::Found;
use super::system::Empty;
use super::tasks::role_models::ANY_CLAUDE;
use super::{config_file, workspace_config};
use crate::config::DaemonConfig;
use crate::domain::{Call, Domain, Registry};
use crate::runtime::Runtime;
use crate::store::Store;
use crate::supervisor::trust::{
    GrantOptions, claude_config_home, grant_claude_trust, project_dirs,
};

/// Where people keep their repositories, for someone who never ran Claude in one.
const USUAL: [&str; 9] = [
    "repos",
    "code",
    "dev",
    "src",
    "projects",
    "Projects",
    "Developer",
    "work",
    "git",
];
/// What the chat can run on. Workers, leaders and verifiers have more to choose from (`agents.list`).
const CHAT: [&str; 1] = [ANY_CLAUDE];
/// Folders offered. More would be a list to read.
const OFFERED: usize = 3;
/// Folders looked into for that.
const LOOKED_AT: usize = 20;

#[derive(Debug)]
pub struct FirstOpen {
    store: Arc<Store>,
}

#[derive(Debug, Deserialize)]
struct Choose {
    workspace: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
struct Folder {
    path: String,
    repos: usize,
}

#[derive(Debug, Serialize)]
struct Setup {
    needed: bool,
    workspace: Option<Folder>,
    fixed: bool,
    folders: Vec<Folder>,
    programs: [ProgramState; 3],
    chat: [&'static str; 1],
    github: &'static str,
    restart: bool,
}

impl FirstOpen {
    #[must_use]
    pub const fn new(store: Arc<Store>) -> Self {
        Self { store }
    }

    /// Nobody chose a folder on the page yet, and there is none or nothing ever ran here.
    fn needed(&self, cfg: &DaemonConfig, has_folder: bool) -> Result<bool, CaptainError> {
        // Test runs have no person to choose, unless they say so.
        if !cfg.flag("CAPTAIN_SIGN_IN_CHECK") || workspace_config::chosen(&cfg.home).is_some() {
            return Ok(false);
        }
        let any = RunListParams {
            limit: Some(1),
            ..RunListParams::default()
        };
        Ok(!has_folder || self.store.query(|c| c.run_list(&any))?.items.is_empty())
    }

    async fn get(&self, rt: &Runtime, restart: bool) -> Result<Setup, CaptainError> {
        let cfg = &rt.config;
        let set = Some(workspace_config::workspace(cfg)).filter(|w| w.parent().is_some());
        let needed = self.needed(cfg, set.is_some())?;
        let look = cfg.clone();
        let of = set.clone();
        let folders = tokio::task::spawn_blocking(move || {
            let home = look.home.clone();
            let folder = move |p: &Path| Folder {
                path: p.display().to_string(),
                repos: repos_under(p, &home),
            };
            let offered = if needed && of.is_none() {
                likely(&look, &folder)
            } else {
                Vec::new()
            };
            (of.as_deref().map(&folder), offered)
        });
        let (folders, programs, github) =
            tokio::join!(folders, rt.programs.fresh(cfg), github(cfg));
        let (workspace, folders) = folders.unwrap_or_default();
        Ok(Setup {
            needed,
            workspace,
            fixed: workspace_config::given(cfg).is_some(),
            folders,
            programs: states(programs),
            chat: CHAT,
            github: state(github),
            restart,
        })
    }

    async fn choose(&self, rt: &Runtime, p: &Choose) -> Result<Setup, CaptainError> {
        let dir = allowed(&rt.config, &p.workspace)?;
        let before = workspace_config::workspace(&rt.config);
        config_file::change(&rt.config.home, |all| {
            _ = all.insert("workspace".to_owned(), json!(dir));
            Ok(())
        })?;
        // The button says what it allows, so Claude's own question about the folder is answered.
        if let Some(home) = claude_config_home(|k| rt.config.var(k)) {
            let opts = GrantOptions {
                home,
                backup_dir: rt.config.backups_dir.clone(),
            };
            let dirs = [dir.display().to_string()];
            let _ = tokio::task::spawn_blocking(move || grant_claude_trust(&dirs, &opts)).await;
        }
        // Everything that works in the folder got it when the daemon started.
        let restart = workspace_config::workspace(&rt.config) != before;
        self.get(rt, restart).await
    }
}

/// The folder as the daemon goes by it.
fn allowed(cfg: &DaemonConfig, chosen: &str) -> Result<PathBuf, CaptainError> {
    let no = |why: String| CaptainError::new(ErrorCode::Validation, why);
    let dir = Path::new(chosen);
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(no(format!("there is no folder {chosen}")));
    }
    let real = std::fs::canonicalize(dir).map_err(|e| no(format!("{chosen}: {e}")))?;
    if real.parent().is_none() {
        return Err(no(
            "that is the whole disk: choose the folder your repositories are in".into(),
        ));
    }
    if in_home(&cfg.home, &real) {
        return Err(no(format!("{chosen} is Quoll's own folder")));
    }
    if let Some(given) = workspace_config::given(cfg).filter(|g| *g != dir) {
        return Err(no(format!(
            "the folder was set when Quoll was installed: {}",
            given.display()
        ))
        .with_hint("sh install.sh --workspace <folder> sets another one"));
    }
    Ok(dir.to_path_buf())
}

/// Folders with repositories in them, the fullest first: where Claude was used before, and the usual
/// names. macOS asks the person before a program reads Documents and the like, so not those.
fn likely(cfg: &DaemonConfig, folder: &impl Fn(&Path) -> Folder) -> Vec<Folder> {
    let Some(home) = cfg.var("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let known = claude_config_home(|k| cfg.var(k)).map_or_else(Vec::new, |h| project_dirs(&h));
    let mut seen = BTreeMap::<PathBuf, usize>::new();
    for parent in known.iter().filter_map(|d| d.parent()) {
        *seen.entry(parent.to_path_buf()).or_default() += 1;
    }
    let mut dirs: Vec<(PathBuf, usize)> = seen.into_iter().collect();
    dirs.sort_by_key(|(_, times)| std::cmp::Reverse(*times));
    let usual = USUAL.iter().map(|n| home.join(n));
    let mut real = BTreeSet::new();
    let mut out: Vec<Folder> = dirs
        .into_iter()
        .map(|(d, _)| d)
        .chain(usual)
        .filter(|d| may_look(d, &home, &cfg.home))
        // `Projects` and `projects` are one folder on a Mac.
        .filter(|d| {
            let id = std::fs::metadata(d).map(|m| {
                use std::os::unix::fs::MetadataExt as _;
                (m.dev(), m.ino())
            });
            id.is_ok_and(|id| real.insert(id))
        })
        .take(LOOKED_AT)
        .map(|d| folder(&d))
        .filter(|f| f.repos > 0)
        .collect();
    out.sort_by_key(|f| std::cmp::Reverse(f.repos));
    out.truncate(OFFERED);
    out
}

fn may_look(dir: &Path, home: &Path, captain: &Path) -> bool {
    let Ok(below) = dir.strip_prefix(home) else {
        return false;
    };
    let Some(first) = below.iter().next().and_then(|n| n.to_str()) else {
        return false;
    };
    !first.starts_with('.')
        && !super::git::worktrees::ASKS_FIRST.contains(&first)
        && dir.is_dir()
        && !in_home(captain, dir)
}

/// Whether `gh` can open PRs. It reads what is stored; `gh auth status` would ask GitHub.
async fn github(cfg: &DaemonConfig) -> Found {
    if !cfg.flag("CAPTAIN_SIGN_IN_CHECK") {
        return Found::Unknown;
    }
    let out = run(Spec {
        program: "gh",
        args: vec!["auth".into(), "token".into()],
        env: cfg.vars().clone(),
        timeout: Duration::from_secs(10),
        ..Spec::default()
    })
    .await;
    match out.code {
        NOT_STARTED => Found::Missing,
        0 => Found::SignedIn,
        _ => Found::SignedOut,
    }
}

impl Domain for FirstOpen {
    fn name(&self) -> &'static str {
        "setup"
    }

    fn register(self: Arc<Self>, reg: &mut Registry) -> Result<(), CaptainError> {
        let me = Arc::clone(&self);
        reg.method("setup.get", move |_: Empty, call: Call| {
            let me = Arc::clone(&me);
            async move { me.get(&call.rt, false).await.map(|s| json!(s)) }
        })?;
        reg.method("setup.choose", move |p: Choose, call: Call| {
            let me = Arc::clone(&self);
            async move { me.choose(&call.rt, &p).await.map(|s| json!(s)) }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{Harness, script};

    fn repo(at: &Path) {
        std::fs::create_dir_all(at.join(".git")).unwrap();
    }

    fn config(home: &Path, more: &[(&str, &str)]) -> DaemonConfig {
        let captain = home.join(".captain");
        std::fs::create_dir_all(&captain).unwrap();
        let mut vars = vec![
            ("HOME", home.to_str().unwrap()),
            ("CAPTAIN_HOME", captain.to_str().unwrap()),
            ("PATH", "/usr/bin:/bin"),
        ];
        vars.extend_from_slice(more);
        let vars = vars.into_iter().map(|(k, v)| (k.to_owned(), v.to_owned()));
        DaemonConfig::from_vars(vars, home).unwrap()
    }

    #[test]
    fn folders_come_from_where_claude_was_used_and_from_usual_names() {
        let d = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(d.path()).unwrap();
        for r in [
            "clients/a",
            "clients/b",
            "repos/one",
            "Documents/x",
            "repos2/y",
        ] {
            repo(&home.join(r));
        }
        std::fs::create_dir_all(home.join("dev")).unwrap();
        let used = |p: &str| home.join(p).display().to_string();
        let projects = json!({"projects": {
            used("clients/a"): {}, used("Documents/x"): {}, used(".captain/worktrees/t"): {},
            used("gone/z"): {}, used(""): {},
        }});
        std::fs::write(home.join(".claude.json"), projects.to_string()).unwrap();
        let cfg = config(&home, &[]);
        let count = |p: &Path| Folder {
            path: p.display().to_string(),
            repos: repos_under(p, &cfg.home),
        };
        let found = likely(&cfg, &count);
        let found: Vec<_> = found.iter().map(|f| (f.path.clone(), f.repos)).collect();
        assert_eq!(found, [(used("clients"), 2), (used("repos"), 1)]);
    }

    #[test]
    fn what_cannot_be_the_folder_is_refused() {
        let d = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(d.path()).unwrap();
        std::fs::create_dir_all(home.join("repos")).unwrap();
        // `/`, as launchd starts it: no folder was given.
        let cfg = config(&home, &[("CAPTAIN_WORKSPACE", "/")]);
        let inside = cfg.home.join("worktrees");
        std::fs::create_dir_all(&inside).unwrap();
        for bad in ["/", "repos", "/nowhere/at/all", inside.to_str().unwrap()] {
            assert!(allowed(&cfg, bad).is_err(), "{bad}");
        }
        let good = home.join("repos");
        assert_eq!(allowed(&cfg, good.to_str().unwrap()).unwrap(), good);
        let fixed = config(&home, &[("CAPTAIN_WORKSPACE", "/srv")]);
        assert!(allowed(&fixed, good.to_str().unwrap()).is_err());
    }

    #[tokio::test]
    async fn the_page_comes_once_and_the_choice_is_kept() {
        let bin = tempfile::tempdir().unwrap();
        let claude = bin.path().join("claude");
        script(&claude, "#!/bin/sh\necho '{\"loggedIn\": false}'\n");
        let person = bin.path().join("person");
        std::fs::create_dir_all(&person).unwrap();
        std::fs::write(person.join(".claude.json"), "{}").unwrap();
        let h = Harness::with_vars(&[
            ("CAPTAIN_SIGN_IN_CHECK", "1"),
            ("CAPTAIN_CLAUDE_PATH", claude.to_str().unwrap()),
            ("CAPTAIN_CODEX_PATH", "/nonexistent"),
            ("CAPTAIN_GEMINI_PATH", "/nonexistent"),
            ("HOME", person.to_str().unwrap()),
        ])
        .await;
        std::fs::create_dir_all(&h.rt.config.home).unwrap();
        let first = h.ok("setup.get", json!({})).await;
        assert_eq!(first["needed"], true, "{first}");
        assert_eq!(
            first["programs"][0],
            json!({"program": "claude", "state": "signed_out"})
        );
        assert_eq!(first["fixed"], true);
        assert_eq!(first["workspace"]["repos"], 1);

        let ws = h.ws.display().to_string();
        let after = h.ok("setup.choose", json!({"workspace": ws})).await;
        assert_eq!(after["needed"], false, "{after}");
        assert_eq!(after["restart"], false, "it works there already");
        let trusted = std::fs::read_to_string(person.join(".claude.json")).unwrap();
        assert!(trusted.contains("hasTrustDialogAccepted"), "{trusted}");
    }

    #[tokio::test]
    async fn a_test_run_is_asked_nothing() {
        let h = Harness::new(true).await;
        assert_eq!(h.ok("setup.get", json!({})).await["needed"], false);
    }
}
