//! What a task started with Docker Compose outlives it: containers are Docker's children, not the
//! agent's. After the task's worktree was gone they went on, with their volumes, networks and images
//! (exploratory test with real Docker, 12/28). All of it is known by the project's name, which is the
//! task's own (`compose.rs`).

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use super::Worktrees;
use crate::domains::proc::{self, Output, Spec};

const LABEL: &str = "com.docker.compose.project";
/// Docker answers at once or, when it is not running, not at all.
const TIMEOUT: Duration = Duration::from_secs(30);

async fn docker(args: &[&str]) -> Output {
    proc::run(Spec {
        program: "docker",
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        env: proc::host_env(),
        timeout: TIMEOUT,
        ..Spec::default()
    })
    .await
}

/// `project` is the one of the worktree `name`, or one its agent put beside it, and not that of a
/// variant of its trial (`<name>-try-1`), which has a worktree of its own.
fn is_of(name: &str, project: &str) -> bool {
    project.strip_prefix(name).is_some_and(|rest| {
        rest.is_empty() || (rest.starts_with('-') && !rest.starts_with("-try-"))
    })
}

/// The projects of worktree `name` that still have something of `kind`.
async fn projects(name: &str, kind: &[&str]) -> Option<BTreeSet<String>> {
    let format = format!("{{{{.Label \"{LABEL}\"}}}}");
    let filter = format!("label={LABEL}");
    let args = [kind, &["--filter", &filter, "--format", &format]].concat();
    let out = docker(&args).await;
    let found = out.stdout.lines().map(str::trim);
    (out.code == 0).then(|| {
        found
            .filter(|p| is_of(name, p))
            .map(str::to_owned)
            .collect()
    })
}

/// Removes what `list` finds of `project`, as long as its name is one Compose made from the
/// project's: one with a name of its own (`name: pgdata`) may be in use by the person since.
async fn clear(project: &str, list: &[&str], remove: &[&str]) {
    let filter = format!("label={LABEL}={project}");
    let out = docker(&[list, &["--filter", &filter]].concat()).await;
    let made = |n: &&str| {
        n.strip_prefix(project)
            .is_some_and(|rest| rest.starts_with(['_', '-']))
    };
    let names: Vec<&str> = out.stdout.lines().map(str::trim).filter(made).collect();
    if names.is_empty() {
        return;
    }
    let out = docker(&[remove, &names].concat()).await;
    if out.code != 0 {
        tracing::warn!(
            project,
            stderr = out.stderr.trim(),
            "Docker kept something of a task"
        );
    }
}

impl Worktrees {
    /// Ends the containers of the worktree at `path`, which is about to go, and removes what Docker
    /// keeps for them.
    pub(super) async fn clear_compose(&self, path: &Path) {
        let Some(name) = self.compose_project(path) else {
            return;
        };
        if !self.has_compose(path).await {
            return;
        }
        let Some(mut all) = projects(&name, &["ps", "--all"]).await else {
            return;
        };
        for kind in [["volume", "ls"], ["network", "ls"]] {
            all.extend(projects(&name, &kind).await.unwrap_or_default());
        }
        for project in all {
            let filter = format!("label={LABEL}={project}");
            let ids = docker(&["ps", "--all", "--quiet", "--filter", &filter]).await;
            let ids: Vec<&str> = ids.stdout.split_whitespace().collect();
            if !ids.is_empty() {
                docker(&[&["rm", "--force", "--volumes"], ids.as_slice()].concat()).await;
            }
            let names = ["--format", "{{.Name}}"];
            clear(
                &project,
                &[&["network", "ls"], &names[..]].concat(),
                &["network", "rm"],
            )
            .await;
            clear(
                &project,
                &[&["volume", "ls"], &names[..]].concat(),
                &["volume", "rm"],
            )
            .await;
            let images = ["image", "ls", "--format", "{{.Repository}}:{{.Tag}}"];
            clear(&project, &images, &["image", "rm"]).await;
            tracing::info!(
                project,
                containers = ids.len(),
                "a task's Compose project removed"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_projects_of_the_worktree() {
        for p in ["t_1", "t_1-db"] {
            assert!(is_of("t_1", p), "{p}");
        }
        for p in ["", "infra", "t_12", "t_1-try-1", "t_1-try-1-db"] {
            assert!(!is_of("t_1", p), "{p}");
        }
        assert!(is_of("t_1-try-1", "t_1-try-1"));
    }
}
