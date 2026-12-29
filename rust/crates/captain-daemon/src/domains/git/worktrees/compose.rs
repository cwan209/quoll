//! Docker Compose names a project after the folder its file is in, or as the file says. With the
//! file in `infra/`, or a fixed `name:`, a task's containers and volumes had the names of the
//! person's: `docker compose up` in a worktree took the place of the person's running database, and
//! `down -v` deleted its data (exploratory test with real Docker, 12/28). The environment beats both.

use std::path::Path;

use super::Worktrees;

pub(super) const COMPOSE_PROJECT: &str = "COMPOSE_PROJECT_NAME";

const FILES: [&str; 6] = [
    ":(glob)**/compose.yml",
    ":(glob)**/compose.yaml",
    ":(glob)**/compose.*.yml",
    ":(glob)**/compose.*.yaml",
    ":(glob)**/docker-compose*.yml",
    ":(glob)**/docker-compose*.yaml",
];

impl Worktrees {
    /// The Compose project of what runs in the worktree at `path`: its name, which no other has.
    #[must_use]
    pub fn compose_project(&self, path: &Path) -> Option<String> {
        let name = path.file_name().filter(|_| self.is_owned(path))?;
        Some(name.to_string_lossy().to_lowercase())
    }

    pub(super) async fn has_compose(&self, path: &Path) -> bool {
        let args: Vec<&str> = ["ls-files", "--"].into_iter().chain(FILES).collect();
        let files = self.g(path, &args).await;
        files.is_ok_and(|f| !f.trim().is_empty())
    }

    /// What a task waits for before it runs what only one at a time can: one name for the whole
    /// repository. Left to choose, one of five agents took the container's name and the others the
    /// project's, and two suites ran into each other six times (real Claude, 12/29).
    pub(crate) async fn turn_name(&self, path: &Path) -> String {
        let repo = self.repo_of_worktree(path).await.ok().flatten();
        let name = repo.as_deref().and_then(|r| Path::new(r).file_name());
        let name = name.map(|n| n.to_string_lossy().into_owned());
        let plain = |c: char| {
            let fits = c.is_ascii_alphanumeric() || "-_.".contains(c);
            if fits { c } else { '-' }
        };
        let name: String = name
            .unwrap_or_default()
            .chars()
            .take(100)
            .map(plain)
            .collect();
        let name = name.trim_start_matches('.');
        if name.is_empty() { "docker" } else { name }.to_owned()
    }

    /// What an agent is told about it, where the repository has Compose files.
    pub async fn about_compose(&self, path: &Path) -> Option<String> {
        let project = self.compose_project(path)?;
        if !self.has_compose(path).await {
            return None;
        }
        let turn = self.turn_name(path).await;
        Some(format!(
            "Docker is shared with the person and other tasks. {COMPOSE_PROJECT} is set to `{project}`, so that Compose keeps this task's containers and volumes apart from theirs: leave it set. For a second project beside it use `docker compose -p {project}-<name>`. Never stop, replace or remove containers, volumes or networks of other projects. If a port is taken, use another one. A script or make target of the repository that fixes the project itself (`-p <name>`), a container's name (`container_name:`, `docker run --name`) or a port is not kept apart: two tasks running it at once use the same containers, and either can fail or show the other's result. If it takes the name and port as variables, give it your own (`make <target> <VARIABLE>=...`). If not, run it as `capi turn {turn} -- <command>`, with exactly this name, which every task here uses, and in the background when it is slow: it waits until no other task runs one, starts at once then, and ends with the command's own exit code. Never look yourself whether a container is there or free, not before it and not in a loop, even where a brief says to. If Docker is not running, never stop or restart it: `open -a Docker` starts Docker Desktop on a Mac. When you no longer need yours, run `docker compose down`, without `-v` where the file gives a volume a fixed `name:`, since that one is the person's too."
        ))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use super::super::tests::fx;
    use super::*;
    use crate::testkit::{commit_file, create};

    #[tokio::test]
    async fn every_worktree_has_a_project_of_its_own() {
        let f = fx();
        let ws = f.tmp.path().join("ws");
        let t = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        let p = Path::new(&w.path);
        assert_eq!(f.wt.compose_project(p).as_deref(), Some(t.id.as_str()));
        assert_eq!(f.wt.compose_project(&ws), None);
        assert_eq!(f.wt.about_compose(p).await, None);

        std::fs::create_dir(ws.join("infra")).unwrap();
        commit_file(&ws, "infra/docker-compose.yml", "services: {}\n");
        let t = create(&f.store, json!({"title": "t"}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        let said = f.wt.about_compose(Path::new(&w.path)).await.unwrap();
        assert!(said.contains(&format!("`{}`", t.id)), "{said}");
        assert!(said.contains("`capi turn ws -- <command>`"), "{said}");
    }
}
