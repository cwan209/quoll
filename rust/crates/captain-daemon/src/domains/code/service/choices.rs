//! `task.choices`: a worker names what it decided that nobody told it, at the line that does it.
//! The line is checked here, so that a wrong one is mended by the worker and not met by the person.

use std::path::Path;

use captain_core::domains::tasks::{Choice, SetChoices};
use captain_protocol::{CaptainError, ErrorCode};
use serde::{Deserialize, Serialize};

use super::super::paths::{clean_rel, inside};
use super::Code;
use crate::domain::Call;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Params {
    pub id: String,
    #[serde(default)]
    pub choices: Vec<String>,
    /// Takes off those named before, ahead of the new ones.
    pub off: Option<bool>,
}

/// More than these nobody reads first (Luke 1/1).
const MOST: usize = 3;

#[derive(Debug, Serialize)]
pub struct Named {
    pub choices: Vec<Choice>,
}

fn wrong(said: &str, why: &str) -> CaptainError {
    CaptainError::new(ErrorCode::Validation, format!("“{said}”: {why}"))
        .with_hint("write \"<file>:<line> | <what it does now> | <what else it could do>\", the file as the task's diff lists it (capi code diff <task>)")
}

/// The file, the line, what it does, and what else it could do.
fn parts(said: &str) -> Option<(&str, usize, &str, &str)> {
    let mut of = said.splitn(3, '|').map(str::trim);
    let (path, line) = of.next()?.rsplit_once(':')?;
    let what = of.next().filter(|w| !w.is_empty())?;
    Some((
        path,
        line.trim().parse().ok()?,
        what,
        of.next().unwrap_or_default(),
    ))
}

impl Code {
    pub(super) async fn name_choices(
        &self,
        p: &Params,
        call: &Call,
    ) -> Result<Named, CaptainError> {
        let task = self.store.query(|c| c.task_row(&p.id))?;
        // Named in several commands at once, each took the list from before the others, and only one
        // of them stayed (exploratory test, 1/1).
        let _one = self.naming.lock().await;
        let before = self.store.query(|c| c.task_own_choices(&task.id))?;
        // Agents name them in several commands as often as in one, so each adds to the list.
        let mut choices = if p.off == Some(true) {
            Vec::new()
        } else {
            before.clone()
        };
        if !p.choices.is_empty() {
            let rec = self.store.query(|c| c.worktree_for_task(&task.id))?;
            let Some(rec) = rec.filter(|r| Path::new(&r.path).is_dir()) else {
                return Err(CaptainError::new(
                    ErrorCode::Conflict,
                    "the task has no worktree, so there is no line to name",
                ));
            };
            let repo = self.worktrees.repo_for(Some(&task.id)).await?;
            let changed = self.compute(&repo, &task.id, true).await?.files;
            for said in &p.choices {
                let (path, line, what, instead) =
                    parts(said).ok_or_else(|| wrong(said, "not in the form asked for"))?;
                let path = clean_rel(path)?;
                if !changed.iter().any(|f| f.path == path) {
                    return Err(wrong(said, "the task did not change that file"));
                }
                let text = std::fs::read_to_string(inside(Path::new(&rec.path), &path)?)
                    .map_err(|e| wrong(said, &e.to_string()))?;
                let at = line.checked_sub(1).and_then(|n| text.lines().nth(n));
                let Some(at) = at.map(str::trim).filter(|t| !t.is_empty()) else {
                    return Err(wrong(said, "that line is empty or not there"));
                };
                choices.retain(|c| (&c.path, c.line) != (&path, line));
                choices.push(Choice {
                    task_id: task.id.clone(),
                    path,
                    line,
                    text: at.to_owned(),
                    what: what.to_owned(),
                    instead: instead.to_owned(),
                });
            }
        }
        if choices.len() > MOST {
            let list: Vec<String> = before
                .iter()
                .map(|c| format!("{}:{} {}", c.path, c.line, c.what))
                .collect();
            return Err(CaptainError::new(
                ErrorCode::Validation,
                format!("at most {MOST}, and named already: {}", list.join("; ")),
            )
            .with_hint("keep the dearest to get wrong: name the three again with --off"));
        }
        if choices == before {
            return Ok(Named { choices });
        }
        let set = SetChoices {
            id: task.id,
            choices,
        };
        self.store
            .command(call, |c, ctx| c.task_set_choices(ctx, &set))?;
        Ok(Named {
            choices: set.choices,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::testkit::{Harness, commit_file, create};
    use serde_json::json;
    use std::path::Path;

    #[tokio::test]
    async fn what_a_worker_decided_stands_in_the_diff_of_its_task_and_of_those_above() {
        let h = Harness::new(true).await;
        let top = create(&h.store, json!({"title": "top"})).id;
        let t = create(&h.store, json!({"title": "part", "parentId": top})).id;
        let wt = h.domains.worktrees.ensure(&t).await.unwrap();
        commit_file(
            Path::new(&wt.path),
            "a.py",
            "x = 1\n\n  LIMIT = 50\ny = 2\nz = 3\n",
        );
        let name = |choices: serde_json::Value| {
            h.user("task.choices", json!({"id": t, "choices": choices}))
        };

        for (bad, why) in [
            ("a.py:3", "form"),
            ("a.py | cuts", "form"),
            ("b.py:1 | cuts", "did not change"),
            ("a.py:2 | cuts", "empty"),
            ("a.py:9 | cuts", "empty"),
            ("../a.py:1 | cuts", "leaves"),
        ] {
            let e = name(json!([bad])).await.unwrap_err();
            assert!(e.message.contains(why), "{bad}: {}", e.message);
        }
        assert!(
            h.ok("code.diff", json!({"taskId": t}))
                .await
                .get("choices")
                .is_none()
        );

        let (one, two) = tokio::join!(
            name(json!(["a.py:1 | starts at one"])),
            name(json!(["a.py:3 | shows 50"])),
        );
        assert!(one.is_ok() && two.is_ok());
        let named = name(json!(["a.py:3 | shows 50 | all | pages"]))
            .await
            .unwrap();
        assert_eq!(named["choices"].as_array().unwrap().len(), 2, "one a line");
        let many: Vec<String> = (4..6).map(|n| format!("a.py:{n} | more")).collect();
        let e = name(json!(many)).await.unwrap_err();
        assert!(e.message.contains("named already: a.py:1"), "{}", e.message);

        let want = json!([{"taskId": t, "path": "a.py", "line": 3, "text": "LIMIT = 50",
            "what": "shows 50", "instead": "all | pages"}]);
        let again = json!({"id": t, "off": true, "choices": ["a.py:3 | shows 50 | all | pages"]});
        h.ok("task.choices", again).await;
        for id in [&t, &top] {
            assert_eq!(
                h.ok("code.diff", json!({"taskId": id})).await["choices"],
                want
            );
        }
        let one = h
            .ok("code.diff", json!({"taskId": t, "path": "a.py"}))
            .await;
        assert!(one.get("choices").is_none());

        h.ok("task.choices", json!({"id": t, "off": true})).await;
        let none = h.ok("code.diff", json!({"taskId": top})).await;
        assert!(none.get("choices").is_none());
    }
}
