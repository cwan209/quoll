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

    /// What an agent is told about it, where the repository has Compose files.
    pub async fn about_compose(&self, path: &Path) -> Option<String> {
        let project = self.compose_project(path)?;
        if !self.has_compose(path).await {
            return None;
        }
        Some(format!(
            "Docker is shared with the person and other tasks. {COMPOSE_PROJECT} is set to `{project}`, so that Compose keeps this task's containers and volumes apart from theirs: leave it set. For a second project beside it use `docker compose -p {project}-<name>`. Never stop, replace or remove containers, volumes or networks of other projects. If a port is taken, use another one. When you no longer need yours, run `docker compose down`, without `-v` where the file gives a volume a fixed `name:`, since that one is the person's too."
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
    }
}
