//! `codex exec` for one question (codex-cli 0.180.0, its requests read at a stand-in server 1/2):
//! without the switches below it offers a model a shell, other agents, the web and the person's
//! servers. Its tool for patches cannot be taken away; the sandbox writes nothing, and nobody is
//! there to allow more.

use serde_json::Value;

use super::launch::{CLAUDES, CODEX_ENV, OWN_CHOICE};
use super::servers;
use super::toml::string;
use crate::claude_code::launch::host_env;
use crate::claude_code::question::PASSES;
use crate::types::{Answer, NoAnswer, Question, QuestionPlan};

/// What could act, or answer with more than words.
const OFF: [&str; 8] = [
    "plugins",
    "apps",
    "hooks",
    "multi_agent",
    "image_generation",
    "goals",
    "shell_snapshot",
    "sleep_tool",
];
/// How it reads files: in a sandbox that writes nothing and has no network.
const SHELL: [&str; 3] = ["shell_tool", "unified_exec", "view_image"];

/// Codex takes no limit on what an answer costs: only the time it gets holds it back.
pub fn plan(q: &Question) -> QuestionPlan {
    let mut env = host_env(&q.host_env);
    env.retain(|k, _| !k.starts_with(CLAUDES));
    for key in CODEX_ENV {
        if let Some(v) = q.host_env.get(key).filter(|v| !v.is_empty()) {
            env.insert(key.to_owned(), v.clone());
        }
    }
    let mut args: Vec<String> = [
        "exec",
        "--json",
        "--ephemeral",
        "--skip-git-repo-check",
        "--ignore-rules",
        "--sandbox",
        "read-only",
        "--web-search",
        "disabled",
        "--no-subagents",
    ]
    .map(str::to_owned)
    .into();
    let shell = SHELL.iter().filter(|_| !q.reads);
    for off in OFF.iter().chain(shell) {
        args.extend(["--disable".to_owned(), (*off).to_owned()]);
    }
    // The person's own settings are read: their company's server for the model may stand there.
    let mut config = vec![
        "approval_policy=\"never\"".to_owned(),
        "notify=[]".to_owned(),
        "project_doc_max_bytes=0".to_owned(),
        format!("developer_instructions={}", string(&q.system)),
    ];
    config.extend(servers::all_off(&q.host_env, ""));
    for value in config {
        args.extend(["-c".to_owned(), value]);
    }
    if !q.reads {
        // Without a folder to look into, it is a small question.
        args.extend(["--effort".to_owned(), "low".to_owned()]);
    }
    if !q.model.eq_ignore_ascii_case(OWN_CHOICE) {
        args.extend(["--model".to_owned(), q.model.clone()]);
    }
    args.push("-".to_owned());
    QuestionPlan {
        file: q.agent_path.clone().unwrap_or_else(|| "codex".into()),
        args,
        env,
        stdin: q.prompt.clone(),
    }
}

/// The last thing it said, when its turn came to an end.
pub fn answer(stdout: &str) -> Result<Answer, NoAnswer> {
    let (mut text, mut why, mut done) = (None, None, false);
    for e in stdout
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
    {
        let said = |v: &Value| v.as_str().map(str::to_owned);
        match e["type"].as_str() {
            Some("item.completed") if e["item"]["type"] == "agent_message" => {
                text = said(&e["item"]["text"]);
            }
            Some("turn.completed") => done = true,
            Some("turn.failed") => why = said(&e["error"]["message"]),
            Some("error") => why = said(&e["message"]).or(why),
            _ => {}
        }
    }
    match text {
        Some(text) if done => Ok(Answer {
            text,
            cost_usd: None,
        }),
        _ => {
            // Without a sign-in it says so on stderr and prints nothing here.
            let silent = stdout.trim().is_empty();
            let why = why.unwrap_or_else(|| "it printed no result".into());
            Err(NoAnswer {
                passes: silent || PASSES.as_ref().is_some_and(|r| r.is_match(&why)),
                why,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(reads: bool, model: &str) -> Vec<String> {
        let host = [("HOME", "/h"), ("CODEX_HOME", "/c"), ("SECRET", "s")];
        let p = plan(&Question {
            system: "say \"hi\"".into(),
            prompt: "p".into(),
            model: model.into(),
            max_cost_usd: 0.5,
            reads,
            host_env: host.map(|(k, v)| (k.to_owned(), v.to_owned())).into(),
            agent_path: None,
        });
        assert_eq!((p.file.as_str(), p.stdin.as_str()), ("codex", "p"));
        assert!(p.env.contains_key("CODEX_HOME") && !p.env.contains_key("SECRET"));
        p.args
    }

    #[test]
    fn it_gets_a_shell_only_to_read_a_folder() {
        let has = |args: &[String], a: &str| args.iter().any(|x| x == a);
        let small = asked(false, "codex");
        assert!(has(&small, "shell_tool") && has(&small, "low") && !has(&small, "--model"));
        assert!(has(&small, r#"developer_instructions="say \"hi\"""#));
        let looks = asked(true, "gpt-6.2-sol");
        assert!(!has(&looks, "shell_tool") && has(&looks, "read-only"));
        assert!(has(&looks, "gpt-6.2-sol") && has(&looks, "hooks"));
    }

    #[test]
    fn only_a_turn_that_ended_answers() {
        let said = r#"{"type":"turn.started"}
{"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"{\"items\":[]}"}}"#;
        assert!(answer(said).is_err());
        let whole = format!("{said}\n{}", r#"{"type":"turn.completed","usage":{}}"#);
        assert_eq!(answer(&whole).unwrap().text, r#"{"items":[]}"#);
        let limit = r#"{"type":"turn.failed","error":{"message":"You've hit your usage limit."}}"#;
        let no = answer(limit).unwrap_err();
        assert_eq!(
            (no.why.as_str(), no.passes),
            ("You've hit your usage limit.", true)
        );
        assert!(answer("").unwrap_err().passes);
    }
}
