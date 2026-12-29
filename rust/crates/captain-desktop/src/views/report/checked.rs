//! What each verifier in a report said. `task.report` has no verdicts, and the mark beside a check
//! was its task's: a check that failed stood there with a tick once the work was mended
//! (exploratory 12/29).

use std::collections::{BTreeSet, HashMap};

use serde::Deserialize;
use serde_json::Value;

use super::model::Report;
use crate::t;
use crate::views::score;

/// One check's verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// `None`: it ended without a verdict.
    pub pass: Option<bool>,
    /// `没过 0/1`.
    pub words: String,
}

/// The verdicts by the run that gave them. One never changes, so each task is asked about only
/// while a check of it that is over is missing here.
#[derive(Debug, Default)]
pub struct Checked {
    said: HashMap<String, Said>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    verifier_run_id: Option<String>,
    result: String,
    passed: Option<u32>,
    total: Option<u32>,
}

/// The checks in `r` that are over, with their tasks.
fn over(r: &Report) -> impl Iterator<Item = (&str, &str)> {
    r.runs
        .iter()
        .filter(|x| x.role == "verifier" && x.ended_at.is_some())
        .filter_map(|x| Some((x.run_id.as_str(), x.task_id.as_deref()?)))
}

impl Checked {
    #[must_use]
    pub fn said(&self, run: &str) -> Option<&Said> {
        self.said.get(run)
    }

    /// The tasks whose verdicts are still to be read.
    #[must_use]
    pub fn missing(&self, r: &Report) -> BTreeSet<String> {
        over(r)
            .filter(|(run, _)| !self.said.contains_key(*run))
            .map(|(_, task)| task.to_owned())
            .collect()
    }

    /// `verdict.list`'s answer for `task`, asked for when `r` was read.
    pub fn take(&mut self, r: &Report, task: &str, v: &Value) {
        let items = v.get("items").and_then(Value::as_array);
        for i in items.into_iter().flatten() {
            let Ok(i) = Item::deserialize(i) else {
                continue;
            };
            if let Some(run) = i.verifier_run_id {
                let said = Said {
                    pass: Some(i.result == "pass"),
                    words: score::words(&i.result, i.passed, i.total),
                };
                self.said.insert(run, said);
            }
        }
        for (run, _) in over(r).filter(|(_, of)| *of == task) {
            self.said.entry(run.to_owned()).or_insert_with(|| Said {
                pass: None,
                words: t!("没有结论", "no verdict").into(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_check_has_its_own_verdict_and_is_asked_about_once() {
        let run = |id: &str, role: &str, ended: Option<&str>| json!({"runId": id, "taskId": "t_1", "role": role, "endedAt": ended});
        let end = Some("2026-12-29T10:00:00.000Z");
        let runs = json!([
            run("r_w", "worker", end),
            run("r_1", "verifier", end),
            run("r_2", "verifier", end),
            run("r_3", "verifier", end),
            run("r_4", "verifier", None),
        ]);
        let r = Report::parse(&json!({"rootId": "t_1", "runs": runs})).unwrap();
        let mut c = Checked::default();
        assert_eq!(c.missing(&r).into_iter().collect::<Vec<_>>(), ["t_1"]);
        let one = |id: Option<&str>, result: &str, passed: u32| json!({"verifierRunId": id, "result": result, "passed": passed, "total": 1});
        let items = [
            one(Some("r_1"), "fail", 0),
            one(Some("r_2"), "pass", 1),
            one(None, "pass", 1),
        ];
        c.take(&r, "t_1", &json!({ "items": items }));
        let words = |id: &str| c.said(id).map(|s| (s.pass, s.words.as_str()));
        assert_eq!(words("r_1"), Some((Some(false), "没过 0/1")));
        assert_eq!(words("r_2"), Some((Some(true), "通过 1/1")));
        assert_eq!(words("r_3"), Some((None, "没有结论")));
        assert_eq!(words("r_4"), None);
        assert!(c.missing(&r).is_empty());
    }
}
