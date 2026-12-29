//! What an agent is told of the person's things that its worktree uses: their Python, Docker, Maven
//! and databases, folders beside their checkout.

use std::io::Read as _;
use std::path::Path;

use captain_adapters::SpawnSpec;

use super::super::policy::refuse_push_to;
use super::Runs;
use crate::domains::git::worktrees::{SHARED_PYTHON, about_neighbours, put_places};

/// Whether the agent's program is itself a Node script that a Node so old (the first in `path`, by
/// its folder `v16.1.0`) may not start: then the agent working at all comes first.
fn needs_todays_node(program: Option<&str>, path: &str) -> bool {
    let first = path.split(':').next().unwrap_or_default();
    let major = first
        .split('/')
        .find_map(|p| p.strip_prefix('v')?.split_once('.')?.0.parse::<u32>().ok());
    if major.is_none_or(|m| m >= 18) {
        return false;
    }
    let mut head = Vec::new();
    program
        .and_then(|p| std::fs::File::open(p).ok())
        .is_some_and(|f| f.take(100).read_to_end(&mut head).is_ok())
        && head.starts_with(b"#!")
        && String::from_utf8_lossy(&head)
            .lines()
            .next()
            .is_some_and(|l| l.contains("node"))
}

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
        let mut places = w.own_places(&cwd, &spec.host_env).await;
        told.extend(w.about_places(&cwd, &places).await);
        // Into what the agent's own `PATH` is made of, so that `capi` stays in front of it.
        if let Some(at) = places.iter().position(|(k, _)| k == "PATH") {
            let (k, path) = places.swap_remove(at);
            if !needs_todays_node(spec.agent_path.as_deref(), &path) {
                spec.host_env.insert(k, path);
            }
        }
        put_places(&mut spec.captain_env, places);
        if let Ok(repo) = w.repo_for(task_id).await {
            let names = w.neighbours(&cwd, Path::new(&repo)).await;
            told.extend(about_neighbours(&names));
            let main = w.default_branch(Path::new(&repo)).await;
            refuse_push_to(&mut spec.policy, &main);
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn an_agent_that_is_a_node_script_keeps_a_node_it_can_start_with() {
        let d = tempfile::tempdir().unwrap();
        let program = |name: &str, text: &str| {
            let at = d.path().join(name);
            std::fs::write(&at, text).unwrap();
            at.display().to_string()
        };
        let script = program("codex", "#!/usr/bin/env node\nimport x\n");
        let binary = program("claude", "\u{7f}ELF node");
        let path = |v: &str| format!("/h/.nvm/versions/node/{v}/bin:/usr/bin");
        assert!(needs_todays_node(Some(&script), &path("v14.21.3")));
        assert!(!needs_todays_node(Some(&script), &path("v20.1.0")));
        assert!(!needs_todays_node(Some(&binary), &path("v14.21.3")));
        assert!(!needs_todays_node(None, &path("v14.21.3")));
    }
}
