use std::path::Path;

use captain_core::TaskIntent;
use serde_json::json;

use crate::domains::git::worktrees::CatchUp;
use crate::domains::git::worktrees::tests::fx;
use crate::testkit::{commit_file, create, set_intent, sh_git};

const OLD: &str = "# Changelog\n\n## Next\n\n- old\n\n## 1.0\n\n- first\n";

/// `ours` on main and `theirs` in a task's branch, both in place of `OLD`: what the task's branch
/// holds once main is in it, or the files in conflict.
async fn both(file: &str, ours: &str, theirs: &str) -> Result<String, Vec<String>> {
    let f = fx();
    let ws = f.tmp.path().join("ws");
    commit_file(&ws, file, OLD);
    let t = create(&f.store, json!({"title": "t"}));
    let w = f.wt.ensure(&t.id).await.unwrap();
    let at = Path::new(&w.path);
    commit_file(at, file, theirs);
    commit_file(&ws, file, ours);
    let tried = f.wt.merged_commit(at, "HEAD", "main", None, "try").await;
    let got = f.wt.catch_up(&t.id).await.unwrap().unwrap();
    assert_eq!(sh_git(at, &["status", "--porcelain"]), "");
    match got {
        CatchUp::Merged(_) => {
            let now = std::fs::read_to_string(at.join(file)).unwrap();
            let sha = tried.unwrap().unwrap();
            let same = sh_git(at, &["show", &format!("{sha}:{file}")]);
            assert_eq!(same.trim(), now.trim(), "without a working tree too");
            Ok(now)
        }
        CatchUp::OneName(_, names) => panic!("{names}"),
        CatchUp::Conflicts(_, files) => {
            assert_eq!(tried.unwrap().unwrap_err(), files);
            Err(files)
        }
    }
}

fn with(entry: &str) -> String {
    OLD.replace("- old\n", &format!("{entry}- old\n"))
}

#[tokio::test]
async fn both_entries_stay() {
    let got = both("CHANGELOG.md", &with("- main's\n"), &with("- task's\n")).await;
    assert_eq!(got.unwrap(), with("- task's\n- main's\n"));
}

#[tokio::test]
async fn a_section_that_both_began_is_there_once() {
    let new = |e: &str| OLD.replace("- old\n", &format!("- old\n\n### Fixed\n\n- {e}\n"));
    let got = both("CHANGES.md", &new("a"), &new("b")).await.unwrap();
    assert_eq!(got.matches("### Fixed").count(), 1, "{got}");
    assert!(got.contains("- a\n") && got.contains("- b\n"), "{got}");
}

#[tokio::test]
async fn an_agent_decides_about_anything_else() {
    let (a, b) = (with("- a\n"), with("- b\n"));
    let conflict = |f: &str| Err(vec![f.to_owned()]);
    assert_eq!(both("notes.md", &a, &b).await, conflict("notes.md"));
    // A line that one of them changed: both versions would stay.
    let changed = OLD.replace("- old", "- older");
    let file = "CHANGELOG.md";
    assert_eq!(both(file, &a, &changed).await, conflict(file));
    // Main was released meanwhile: the entry would be in the release.
    let released = OLD.replace("## Next\n\n", "## Next\n\n## 1.1\n\n");
    assert_eq!(both(file, &released, &b).await, conflict(file));
}

#[tokio::test]
async fn subtasks_that_each_add_an_entry_all_get_in() {
    let f = fx();
    commit_file(&f.tmp.path().join("ws"), "CHANGELOG.md", OLD);
    let root = create(&f.store, json!({"title": "root"}));
    let wr = f.wt.ensure(&root.id).await.unwrap();
    for name in ["a", "b", "c"] {
        let t = create(&f.store, json!({"title": name, "parentId": root.id}));
        let w = f.wt.ensure(&t.id).await.unwrap();
        // All cut before the first is merged.
        commit_file(
            Path::new(&w.path),
            "CHANGELOG.md",
            &with(&format!("- {name}\n")),
        );
        if name == "c" {
            for t in f.store.query(|c| c.worktrees_below(&root.id)).unwrap() {
                set_intent(&f.store, &t.task_id, TaskIntent::Done);
            }
        }
    }
    assert!(f.wt.integrate(&root.id).await.unwrap().is_empty());
    let got = std::fs::read_to_string(Path::new(&wr.path).join("CHANGELOG.md")).unwrap();
    for name in ["a", "b", "c"] {
        assert_eq!(got.matches(&format!("- {name}\n")).count(), 1, "{got}");
    }
}
