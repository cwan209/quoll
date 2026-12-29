//! GitHub refuses a push with a secret in any of its commits. In a tree of subtasks that came out
//! only when the whole tree was done, merged into commits that no agent can write anew (exploratory
//! test, 12/27). So tokens that cannot be mistaken for anything else are looked for when a task is
//! handed over, while they are still its own.

use std::path::Path;

use captain_protocol::CaptainError;
use regex::Regex;

use super::Worktrees;

/// Whose token, and how it looks: for git too, so without `\b` and `\d`.
const TOKENS: [(&str, &str); 8] = [
    (
        "a GitHub token",
        "(gh[pousr]_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{82})",
    ),
    ("a GitLab token", "glpat-[A-Za-z0-9_-]{20}"),
    (
        "a Slack token",
        "xox[bp]-[0-9]{10,13}-[0-9]{10,13}-[A-Za-z0-9-]{24,}",
    ),
    ("a Stripe live key", "[rs]k_live_[A-Za-z0-9]{24,}"),
    ("an Anthropic API key", "sk-ant-api03-[A-Za-z0-9_-]{93}"),
    (
        "an OpenAI API key",
        "sk-[A-Za-z0-9_-]{20,}T3BlbkFJ[A-Za-z0-9_-]{20,}",
    ),
    (
        "a SendGrid API key",
        "SG[.][A-Za-z0-9_-]{22}[.][A-Za-z0-9_-]{43}",
    ),
    ("an npm token", "npm_[A-Za-z0-9]{36}"),
];

impl Worktrees {
    /// What looks like a token in lines the task's commits add, each with its file; never the token
    /// itself. None for a repository that is not at GitHub, and for commits on a remote already.
    pub async fn secrets(&self, task_id: &str) -> Result<Vec<String>, CaptainError> {
        let Some(rec) = self.live_record(task_id).await? else {
            return Ok(Vec::new());
        };
        if !self.is_at_github(Path::new(&rec.repo)).await {
            return Ok(Vec::new());
        }
        let own = self.own_work(&rec).await?;
        Ok(self.secrets_since(Path::new(&rec.path), &own.base).await)
    }

    async fn secrets_since(&self, dir: &Path, base: &str) -> Vec<String> {
        let any: Vec<&str> = TOKENS.iter().map(|(_, how)| *how).collect();
        // Only files with such a line are printed.
        let find = format!("-G{}", any.join("|"));
        let range = format!("{base}..HEAD");
        let args = [
            "log",
            "-p",
            "--unified=0",
            "--format=",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--dst-prefix=b/",
            &find,
            &range,
            "--not",
            "--remotes",
        ];
        named(&self.raw(dir, &args).await.stdout)
    }
}

fn named(patch: &str) -> Vec<String> {
    let tokens: Vec<(&str, Regex)> = TOKENS
        .iter()
        .filter_map(|(name, how)| Some((*name, Regex::new(how).ok()?)))
        .collect();
    let mut out = Vec::new();
    let mut file = "";
    for line in patch.lines() {
        if let Some(name) = line.strip_prefix("+++ b/") {
            file = name.trim_end();
        } else if let Some(added) = line.strip_prefix('+') {
            for (name, _) in tokens.iter().filter(|(_, how)| how.is_match(added)) {
                let found = format!("{name} in {file}");
                if !out.contains(&found) {
                    out.push(found);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::tests::fx;
    use super::*;
    use crate::testkit::{commit_file, create, sh_git};

    /// Put together here: a whole one in this file is what GitHub would refuse.
    fn token() -> String {
        format!("{}_{}", "npm", "a1".repeat(18))
    }

    #[tokio::test]
    async fn a_token_is_found_even_after_a_commit_deleted_it() {
        let f = fx();
        let id = create(&f.store, json!({"title": "t"})).id;
        let w = f.wt.ensure(&id).await.unwrap();
        let dir = Path::new(&w.path);
        commit_file(dir, "plain.txt", "npm_config_registry=x\n");
        assert!(f.wt.secrets_since(dir, &w.base_sha).await.is_empty());
        commit_file(dir, "a b.js", &format!("const t = '{}'\n", token()));
        commit_file(dir, "a b.js", "const t = process.env.T\n");
        let found = f.wt.secrets_since(dir, &w.base_sha).await;
        assert_eq!(found, ["an npm token in a b.js"]);
        commit_file(dir, "配置.js", &format!("const t = '{}'\n", token()));
        let found = f.wt.secrets_since(dir, &w.base_sha).await;
        assert!(
            found.contains(&"an npm token in 配置.js".to_owned()),
            "{found:?}"
        );
    }

    #[tokio::test]
    async fn taking_out_an_old_one_is_no_find() {
        let f = fx();
        let id = create(&f.store, json!({"title": "t"})).id;
        let w = f.wt.ensure(&id).await.unwrap();
        let dir = Path::new(&w.path);
        commit_file(dir, "a.js", &token());
        let there = sh_git(dir, &["rev-parse", "HEAD"]);
        commit_file(dir, "a.js", "gone\n");
        assert!(f.wt.secrets_since(dir, there.trim()).await.is_empty());
        sh_git(dir, &["update-ref", "refs/remotes/origin/there", "HEAD"]);
        assert!(f.wt.secrets_since(dir, &w.base_sha).await.is_empty());
    }
}
