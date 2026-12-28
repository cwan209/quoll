//! What an agent is told of the person's things that its worktree uses: their Python, Docker, Maven
//! and databases, folders beside their checkout.

use std::path::Path;

use captain_adapters::SpawnSpec;

use super::Runs;
use crate::domains::git::worktrees::{SHARED_PYTHON, about_neighbours};

impl Runs {
    pub(super) async fn tell_surroundings(&self, spec: &mut SpawnSpec, task_id: Option<&str>) {
        let Some(w) = &self.worktrees else {
            return;
        };
        let cwd = Path::new(&spec.cwd).to_path_buf();
        let mut told = Vec::new();
        if let Some(dirs) = w.own_python(&cwd, &spec.host_env).await {
            spec.captain_env.insert("PYTHONPATH".into(), dirs);
            told.push(SHARED_PYTHON.to_owned());
        }
        let places = w.own_places(&cwd, &spec.host_env).await;
        told.extend(w.about_places(&cwd, &places).await);
        spec.captain_env.extend(places);
        if let Ok(repo) = w.repo_for(task_id).await {
            let names = w.neighbours(&cwd, Path::new(&repo)).await;
            told.extend(about_neighbours(&names));
        }
        for text in told {
            let p = &mut spec.policy.append_prompt;
            *p = Some(
                p.take()
                    .map_or_else(|| text.clone(), |a| format!("{a}\n\n{text}")),
            );
        }
    }
}
