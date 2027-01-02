//! One question to a model that can do nothing but answer: for lessons, `task.improve` and lookouts.

use std::path::Path;
use std::time::Duration;

use captain_adapters::pick::{agent_of, path_variable};
use captain_adapters::{Answer, NoAnswer, Question};
use captain_core::RunRole;

use super::super::proc::{self, Spec};
use super::super::programs::{Found, Programs};
use super::super::runs::default_adapters;
use super::super::tasks::role_models::{ANY_CODEX, chosen};
use super::super::text::clip;
use crate::config::DaemonConfig;
use crate::runtime::Runtime;

pub struct Asked<'a> {
    pub system: &'a str,
    pub prompt: String,
    pub model: &'a str,
    pub max_cost_usd: f64,
    pub within: Duration,
    /// A folder whose files it may read; without one it has no tools at all.
    pub reads: Option<&'a Path>,
}

/// The model for a question that is `role`'s kind of work, by the person's own choice for that role.
/// `None`: nobody chose, and Claude is there.
pub async fn model_for(rt: &Runtime, role: RunRole) -> Option<String> {
    pick(&rt.config, rt.programs.known(&rt.config).await, role)
}

fn pick(cfg: &DaemonConfig, found: Programs, role: RunRole) -> Option<String> {
    let out = |f| matches!(f, Found::Missing | Found::SignedOut);
    let wanted = chosen(cfg, found, role).filter(|m| match agent_of(m) {
        "codex" => !out(found.codex),
        // The Antigravity CLI is not asked single questions yet.
        "gemini" => false,
        _ => !out(found.claude),
    });
    wanted.or_else(|| found.only_codex().then(|| ANY_CODEX.to_owned()))
}

pub async fn ask(rt: &Runtime, asked: Asked<'_>) -> Result<Answer, NoAnswer> {
    let cfg = &rt.config;
    let program = agent_of(asked.model);
    let q = Question {
        system: asked.system.into(),
        prompt: asked.prompt,
        model: asked.model.into(),
        max_cost_usd: asked.max_cost_usd,
        reads: asked.reads.is_some(),
        host_env: cfg.vars().clone(),
        agent_path: cfg.var(path_variable(program)).map(str::to_owned),
    };
    let (agent, plan) = default_adapters()
        .remove(program)
        .and_then(|a| {
            let plan = a.question_plan(&q)?;
            Some((a, plan))
        })
        .ok_or_else(|| NoAnswer {
            why: format!("{program} answers no single question"),
            passes: true,
        })?;
    let out = proc::run(Spec {
        program: &plan.file,
        args: plan.args,
        cwd: Some(asked.reads.unwrap_or(&cfg.home)),
        env: plan.env,
        stdin: Some(&plan.stdin),
        timeout: asked.within,
        ..Spec::default()
    })
    .await;
    agent.answer(&out.stdout).map_err(|mut no| {
        let said = clip(&out.stderr, 300);
        if !said.is_empty() {
            no.why = format!("{}: {said}", no.why);
        }
        no.passes |= out.code == proc::NOT_STARTED
            || (out.stdout.trim().is_empty() && machine_fault(&out.stderr));
        no
    })
}

/// The agent ended at a file or folder the system refused it, before it asked anything. That says
/// nothing about the question: counted against a task, a closed temporary folder made its lessons
/// be passed over for good (12/24).
fn machine_fault(stderr: &str) -> bool {
    const REFUSED: [&str; 10] = [
        "EACCES", "EEXIST", "EIO", "EMFILE", "ENFILE", "ENOENT", "ENOMEM", "ENOSPC", "EPERM",
        "EROFS",
    ];
    stderr
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| REFUSED.contains(&word))
}

/// The JSON object in a model's answer, whatever it wrote around it.
pub fn json(answer: &str) -> &str {
    answer
        .find('{')
        .zip(answer.rfind('}'))
        .and_then(|(from, to)| answer.get(from..=to))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Harness;

    #[tokio::test]
    async fn the_persons_choice_answers_or_else_who_is_signed_in() {
        let h = Harness::new(true).await;
        let cfg = &h.rt.config;
        let choose = |model: &str| {
            std::fs::create_dir_all(&cfg.home).unwrap();
            let all = serde_json::json!({"agents": {"models": {"worker": model}}});
            std::fs::write(cfg.home.join("config.json"), all.to_string()).unwrap();
        };
        let found = |claude, codex| Programs {
            claude,
            codex,
            gemini: Found::SignedIn,
        };
        let (yes, no) = (Found::SignedIn, Found::SignedOut);
        let of = |f| pick(cfg, f, RunRole::Worker);
        assert_eq!(of(found(yes, yes)), None);
        assert_eq!(of(found(no, yes)).as_deref(), Some("codex"));
        choose("gpt-6.2-sol");
        assert_eq!(of(found(yes, yes)).as_deref(), Some("gpt-6.2-sol"));
        assert_eq!(of(found(yes, no)), None, "Claude steps in");
        choose("haiku");
        assert_eq!(of(found(no, yes)).as_deref(), Some("codex"));
        choose("gemini");
        assert_eq!(of(found(yes, yes)), None);
    }

    #[test]
    fn a_refusal_of_the_system_is_told_from_a_crash() {
        assert!(machine_fault(
            "Error: EEXIST: file already exists, mkdir '/tmp/x'"
        ));
        assert!(machine_fault("ENOSPC: no space left on device, write"));
        assert!(!machine_fault("Segmentation fault"));
        assert!(!machine_fault(""));
    }
}
