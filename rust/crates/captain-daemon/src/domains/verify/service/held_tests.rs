use std::path::{Path, PathBuf};

use captain_core::{RunRole, TaskIntent};
use serde_json::json;

use super::super::proven::tests::{Seen, seen};
use super::super::tests::{intent, record, started, until};
use crate::domain::CallOptions;
use crate::testkit::{Harness, commit_file, sh_git};

/// A finished job: its one part is done and checked, and so is the whole. Then `main` moved, with a
/// conflict in `f.txt`.
struct Job {
    s: Seen,
    root: String,
    whole: PathBuf,
}

async fn set(h: &Harness, id: &str, to: &str) {
    let v = h.store.query(|c| c.task_get(id)).unwrap().task.task.version;
    let agent = h.agent(RunRole::Leader, Some(id));
    let p = json!({"id": id, "expectVersion": v, "patch": {"intent": to}});
    h.call_as(&agent, "task.update", p, CallOptions::default())
        .await
        .unwrap();
}

fn verifiers(h: &Harness) -> usize {
    started(h)
        .iter()
        .filter(|r| r.role == RunRole::Verifier)
        .count()
}

async fn passes(h: &Harness, id: &str) {
    let before = verifiers(h);
    set(h, id, "verify").await;
    until(|| verifiers(h) > before).await;
    settled(h, id).await;
    let saved = h.domains.verify.saved.get(id).unwrap();
    for run in &saved.runs {
        let v = json!({"result": "pass", "passed": 1, "total": 1, "summary": super::super::careful::TRIES});
        record(h, run, id, v).await;
    }
    until(|| intent(h, id) == TaskIntent::Done).await;
}

/// Its verifiers are written down.
async fn settled(h: &Harness, id: &str) {
    until(|| {
        let saved = h.domains.verify.saved.get(id);
        saved.is_some_and(|s| !s.runs.is_empty())
    })
    .await;
}

impl Job {
    async fn new(tests: &str) -> Self {
        Self::with_quiet(tests, None).await
    }

    /// `quiet`: the tests of a second part, which is finished by them alone. It may have run none.
    async fn with_quiet(tests: &str, quiet: Option<&[&str]>) -> Self {
        let h = Harness::with_vars(&[("CAPTAIN_AUTO_VERIFY", "1")]).await;
        let mut ids: Vec<String> = Vec::new();
        for title in ["whole", "part"] {
            let mut p = json!({"title": title, "brief": "do it", "acceptance": "1. it works"});
            if let Some(root) = ids.first() {
                p["parentId"] = json!(root);
                p["verify"] = json!("own");
            }
            let id = h.ok("task.create", p).await["task"]["id"].clone();
            ids.push(id.as_str().unwrap().to_owned());
        }
        let root = ids[0].clone();
        let whole = PathBuf::from(h.domains.worktrees.ensure(&root).await.unwrap().path);
        let h = match quiet {
            Some(lines) => quiet_part(h, &root, lines).await,
            None => h,
        };
        let s = seen(h, ids[1].clone()).await;
        commit_file(s.worker.cwd.as_ref(), "f.txt", "ours\n");
        s.runs(tests, true, true, |_| ()).await;
        passes(&s.h, &s.id).await;
        let quiet = quiet.is_none();
        until(|| whole.join("f.txt").exists() && (quiet || whole.join("g.txt").exists())).await;
        passes(&s.h, &root).await;
        let main = s.h.ws.clone();
        commit_file(&main, "f.txt", "theirs\n");
        commit_file(&main, "new.txt", "theirs\n");
        Self { s, root, whole }
    }

    fn part(&self) -> &Path {
        self.s.worker.cwd.as_ref()
    }

    /// The part takes `main` in, solves the conflict and passes its own check.
    async fn solves(&self) {
        set(&self.s.h, &self.s.id, "todo").await;
        take_main(self.part());
        passes(&self.s.h, &self.s.id).await;
        let whole = self.whole.join("f.txt");
        until(|| std::fs::read_to_string(&whole).is_ok_and(|t| t.contains("theirs"))).await;
    }

    /// Whether a verifier looks at the whole once it is handed over again.
    async fn needs_look(&self) -> bool {
        let h = &self.s.h;
        let before = verifiers(h);
        if intent(h, &self.root) == TaskIntent::Done {
            set(h, &self.root, "todo").await;
        }
        set(h, &self.root, "verify").await;
        until(|| verifiers(h) > before || intent(h, &self.root) == TaskIntent::Done).await;
        verifiers(h) > before
    }
}

async fn quiet_part(h: Harness, root: &str, lines: &[&str]) -> Harness {
    let p = json!({"title": "quiet", "brief": "b", "acceptance": "1. it works", "parentId": root});
    let id = h.ok("task.create", p).await["task"]["id"].clone();
    let s = seen(h, id.as_str().unwrap().to_owned()).await;
    commit_file(s.worker.cwd.as_ref(), "g.txt", "quiet\n");
    for line in lines {
        s.runs(line, true, true, |_| ()).await;
    }
    if lines.is_empty() {
        passes(&s.h, &s.id).await;
    } else {
        set(&s.h, &s.id, "verify").await;
        until(|| intent(&s.h, &s.id) == TaskIntent::Done).await;
        assert_eq!(verifiers(&s.h), 0, "on its tests alone");
    }
    s.h
}

fn take_main(at: &Path) {
    let take = "alias.take=!git merge -q main || true";
    sh_git(at, &["-c", take, "take"]);
    std::fs::write(at.join("f.txt"), "ours\ntheirs\n").unwrap();
    sh_git(at, &["add", "f.txt"]);
    sh_git(at, &["commit", "-q", "--no-edit"]);
}

/// Real Claude, 12/31: four PRs of one job took 18 minutes to merge.
#[tokio::test]
async fn a_conflict_that_a_part_solved_brings_no_second_look_at_the_whole() {
    let j = Job::new("grep -q ours f.txt # test").await;
    j.solves().await;
    assert!(!j.needs_look().await);
    let h = &j.s.h;
    let last = h
        .store
        .query(|c| c.verdict_list(&j.root))
        .unwrap()
        .remove(0);
    assert_eq!(last.summary, "tests passed: `grep -q ours f.txt # test`");
    let past = h
        .ok("task.history", json!({"id": j.root}))
        .await
        .to_string();
    assert!(past.contains("Not checked as a whole again"), "{past}");
}

#[tokio::test]
async fn tests_that_fail_on_the_whole_bring_a_verifier() {
    let j = Job::new("! grep -q theirs f.txt # test").await;
    j.solves().await;
    assert!(j.needs_look().await);
}

#[tokio::test]
async fn what_no_part_was_checked_for_is_looked_at() {
    let tests = "grep -q ours f.txt # test";
    let j = Job::new(tests).await;
    set(&j.s.h, &j.root, "todo").await;
    take_main(&j.whole);
    assert!(j.needs_look().await, "solved in the whole itself");

    let j = Job::new(tests).await;
    j.solves().await;
    if intent(&j.s.h, &j.root) == TaskIntent::Done {
        set(&j.s.h, &j.root, "todo").await;
    }
    commit_file(&j.whole, "more.txt", "new work\n");
    assert!(j.needs_look().await, "work of its own");

    let j = Job::new(tests).await;
    j.solves().await;
    let h = &j.s.h;
    let v = h
        .store
        .query(|c| c.task_get(&j.root))
        .unwrap()
        .task
        .task
        .version;
    let patch = json!({"acceptance": "1. it works\n2. it is fast"});
    h.ok(
        "task.update",
        json!({"id": j.root, "expectVersion": v, "patch": patch}),
    )
    .await;
    assert!(j.needs_look().await, "another criterion");
}

/// One more subtask of the finished job, done and passed; `file` is what it commits.
async fn one_more(j: &Job, file: Option<&str>) {
    let h = &j.s.h;
    h.rt.clock.advance(60_000);
    let p = json!({"title": "more", "brief": "b", "acceptance": "1. a", "parentId": j.root,
        "phase": "approved", "verify": "own"});
    let id = h.ok("task.create", p).await["task"]["id"].clone();
    let id = id.as_str().unwrap();
    assert_eq!(intent(h, &j.root), TaskIntent::Todo);
    let at = PathBuf::from(h.domains.worktrees.ensure(id).await.unwrap().path);
    if let Some(name) = file {
        commit_file(&at, name, "new\n");
    }
    passes(h, id).await;
}

/// Luke, 12/31: a walkthrough of a finished task's PR belongs to that task.
#[tokio::test]
async fn a_subtask_that_changed_nothing_brings_no_second_look_at_the_whole() {
    let j = Job::new("exit 1 # test").await;
    one_more(&j, None).await;
    assert!(!j.needs_look().await);
    let past = j.s.h.ok("task.history", json!({"id": j.root})).await;
    assert!(past.to_string().contains("changed no file"), "{past}");

    // Again, and then one that adds a file.
    one_more(&j, None).await;
    assert!(!j.needs_look().await);
    one_more(&j, Some("g.txt")).await;
    assert!(j.needs_look().await);
}

/// Round 58 of the daily use, 12/31: PRs of the job had been merged since its check, and after a
/// walkthrough Opus went over all of it for 11 minutes.
#[tokio::test]
async fn nor_does_it_beside_what_was_merged_since() {
    let tests = "grep -q ours f.txt # test";
    let j = Job::new(tests).await;
    j.solves().await;
    one_more(&j, None).await;
    assert!(!j.needs_look().await);

    let j = Job::new(tests).await;
    j.solves().await;
    one_more(&j, Some("g.txt")).await;
    assert!(j.needs_look().await, "nobody knows what tests that file");
}

/// The same day: its three PRs were on main, and the job's branch had last moved before that. It took
/// main in with the walkthrough, and had the same files as main then.
#[tokio::test]
async fn nor_does_it_once_all_of_the_job_is_on_main() {
    let j = Job::new("exit 1 # test").await;
    let (h, main) = (&j.s.h, j.s.h.ws.clone());
    commit_file(&main, "f.txt", "ours\n");
    one_more(&j, None).await;
    sh_git(
        &j.whole,
        &["-c", "alias.take=merge -q --no-edit main", "take"],
    );
    assert!(!j.needs_look().await);
    let past = h.ok("task.history", json!({"id": j.root})).await;
    assert!(past.to_string().contains("changed no file"), "{past}");

    commit_file(&j.whole, "more.txt", "not on main\n");
    one_more(&j, None).await;
    assert!(j.needs_look().await);
}

#[tokio::test]
async fn new_criteria_beside_such_a_subtask_are_looked_at() {
    let j = Job::new("exit 1 # test").await;
    one_more(&j, None).await;
    let h = &j.s.h;
    let v = h.ok("task.get", json!({"id": j.root})).await["task"]["version"].clone();
    let patch = json!({"acceptance": "1. it works\n2. it is fast"});
    h.ok(
        "task.update",
        json!({"id": j.root, "expectVersion": v, "patch": patch}),
    )
    .await;
    assert!(j.needs_look().await);
}

/// The part with the conflict passes, and what came from main breaks another one that no verifier
/// had looked at by itself (doubt of another thread, 12/31).
#[tokio::test]
async fn the_tests_of_every_part_are_run() {
    let tests = "grep -q ours f.txt # test";
    let broken = "test ! -e new.txt";
    let j = Job::with_quiet(tests, Some(&[broken])).await;
    j.solves().await;
    assert!(j.needs_look().await, "its only tests");

    let j = Job::with_quiet(tests, Some(&[broken, "grep -q quiet g.txt # test"])).await;
    j.solves().await;
    assert!(j.needs_look().await, "not only those it ran last");

    let j = Job::with_quiet(tests, Some(&["grep -q quiet g.txt # test"])).await;
    j.solves().await;
    assert!(!j.needs_look().await, "all pass");
}

#[tokio::test]
async fn a_part_whose_tests_nobody_saw_brings_a_verifier() {
    let j = Job::with_quiet("grep -q ours f.txt # test", Some(&[])).await;
    j.solves().await;
    assert!(j.needs_look().await);
}
