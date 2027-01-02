//! `agents.list` and `agents.choose`: Claude, Codex or Gemini for each role, for the app's settings page and
//! the command line. The choice stands in `config.json`, where the person can also write it.

use std::sync::Arc;

use captain_adapters::pick::{agent_of, called, can_be};
use captain_protocol::{CaptainError, ErrorCode};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::config_file;
use super::programs::{Found, Programs};
use super::system::Empty;
use super::tasks::input::check_model;
use super::tasks::role_models::{ANY_CLAUDE, ANY_CODEX, ANY_GEMINI, ROLES, chosen, usual, written};
use crate::domain::{Call, Domain, Registry};
use crate::runtime::Runtime;

/// The word that leaves a role to Quoll.
const AUTO: &str = "auto";

#[derive(Debug, Default)]
pub struct Agents;

#[derive(Debug, Deserialize)]
struct Choose {
    role: String,
    model: String,
}

#[derive(Debug, Serialize)]
pub(super) struct ProgramState {
    program: &'static str,
    state: &'static str,
}

#[derive(Debug, Serialize)]
struct RoleAgent {
    role: &'static str,
    chosen: Option<String>,
    model: String,
    program: &'static str,
    able: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
struct Listed {
    programs: [ProgramState; 3],
    roles: Vec<RoleAgent>,
}

fn a_role(role: &str) -> String {
    match role {
        "chat" => "the chat".to_owned(),
        other => format!("a {other}"),
    }
}

pub(super) const fn state(found: Found) -> &'static str {
    match found {
        Found::SignedIn => "signed_in",
        Found::SignedOut => "signed_out",
        Found::Missing => "missing",
        Found::Unknown => "unknown",
    }
}

pub(super) fn states(found: Programs) -> [ProgramState; 3] {
    [
        (ANY_CLAUDE, found.claude),
        (ANY_CODEX, found.codex),
        (ANY_GEMINI, found.gemini),
    ]
    .map(|(program, found)| ProgramState {
        program,
        state: state(found),
    })
}

fn program(model: &str) -> &'static str {
    [ANY_CODEX, ANY_GEMINI]
        .into_iter()
        .find(|any| agent_of(any) == agent_of(model))
        .unwrap_or(ANY_CLAUDE)
}

fn listed(rt: &Runtime, found: Programs) -> Listed {
    let mut said = written(&rt.config.home);
    Listed {
        programs: states(found),
        roles: ROLES
            .iter()
            .map(|(name, role, able)| {
                let model =
                    chosen(&rt.config, found, *role).unwrap_or_else(|| usual(&rt.config, *role));
                RoleAgent {
                    role: name,
                    chosen: said.remove(name),
                    program: program(&model),
                    model,
                    able: [ANY_CLAUDE, ANY_CODEX, ANY_GEMINI]
                        .into_iter()
                        .filter(|p| can_be(p, *able))
                        .collect(),
                }
            })
            .collect(),
    }
}

/// Sets `role` to `model` in `config.json`; `None` takes the choice out.
fn put_choice(
    all: &mut Map<String, Value>,
    role: &str,
    model: Option<&str>,
) -> Result<(), CaptainError> {
    let agents = all.entry("agents").or_insert_with(|| json!({}));
    let Some(agents) = agents.as_object_mut() else {
        return Err(config_file::broken("has an \"agents\" that is no {…}"));
    };
    let models = agents.entry("models").or_insert_with(|| json!({}));
    if !models.is_object() {
        *models = json!({});
    }
    if let Some(models) = models.as_object_mut() {
        match model {
            Some(m) => _ = models.insert(role.to_owned(), json!(m)),
            None => _ = models.shift_remove(role),
        }
    }
    Ok(())
}

impl Agents {
    fn choose(rt: &Runtime, p: &Choose) -> Result<(), CaptainError> {
        let model = (p.model != AUTO).then_some(p.model.as_str());
        if let Some(m) = model {
            check_model(m)?;
            let able = ROLES.iter().any(|(n, _, r)| *n == p.role && can_be(m, *r));
            if !able {
                let agent = called(agent_of(m));
                return Err(CaptainError::new(
                    ErrorCode::Validation,
                    format!("{agent} cannot be {} yet", a_role(&p.role)),
                )
                .with_hint("`capi agents list` says what each role can run on"));
            }
        }
        config_file::change(&rt.config.home, |all| put_choice(all, &p.role, model))
    }
}

impl Domain for Agents {
    fn name(&self) -> &'static str {
        "agents"
    }

    fn register(self: Arc<Self>, reg: &mut Registry) -> Result<(), CaptainError> {
        reg.method("agents.list", |_: Empty, call: Call| async move {
            let found = call.rt.programs.fresh(&call.rt.config).await;
            Ok(listed(&call.rt, found))
        })?;
        reg.method("agents.choose", |p: Choose, call: Call| async move {
            Self::choose(&call.rt, &p)?;
            let found = call.rt.programs.known(&call.rt.config).await;
            Ok(listed(&call.rt, found))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::Harness;

    fn with_choice(raw: &str, role: &str, model: Option<&str>) -> Result<String, CaptainError> {
        config_file::edited(raw, |all| put_choice(all, role, model))
    }

    #[test]
    fn a_choice_changes_one_name_and_keeps_the_rest_in_order() {
        let raw = r#"{"git":{"integration":"tree"},"agents":{"userMcp":false},"editor":"zed"}"#;
        let one = with_choice(raw, "worker", Some("codex")).unwrap();
        let line = |s: &str| serde_json::from_str::<Value>(s).unwrap().to_string();
        assert_eq!(
            line(&one),
            r#"{"git":{"integration":"tree"},"agents":{"userMcp":false,"models":{"worker":"codex"}},"editor":"zed"}"#
        );
        let none = with_choice(&one, "worker", None).unwrap();
        assert!(line(&none).contains(r#""models":{}"#));
        assert!(with_choice("", "leader", Some("opus")).is_ok());
        assert!(with_choice(r#"{"agents":{},}"#, "worker", None).is_err());
        assert!(with_choice(r#"{"agents":5}"#, "worker", None).is_err());
    }

    #[tokio::test]
    async fn the_person_chooses_and_sees_what_each_role_runs_on() {
        let h = Harness::new(true).await;
        std::fs::create_dir_all(&h.rt.config.home).unwrap();
        let before = h.ok("agents.list", json!({})).await;
        assert_eq!(before["programs"][0]["state"], "unknown");
        let worker = |v: &Value| v["roles"][1].clone();
        assert_eq!(worker(&before)["role"], "worker");
        assert_eq!(worker(&before)["chosen"], Value::Null);
        assert_eq!(worker(&before)["program"], "claude");
        assert_eq!(
            worker(&before)["able"],
            json!(["claude", "codex", "gemini"])
        );

        let p = json!({"role": "worker", "model": "gpt-6.2-sol"});
        let after = h.ok("agents.choose", p).await;
        assert_eq!(worker(&after)["chosen"], "gpt-6.2-sol");
        assert_eq!(worker(&after)["program"], "codex");
        let p = json!({"role": "worker", "model": "gemini"});
        assert_eq!(worker(&h.ok("agents.choose", p).await)["program"], "gemini");
        let p = json!({"role": "leader", "model": "gemini"});
        let no = h.user("agents.choose", p).await.unwrap_err();
        assert!(no.message.contains("Gemini cannot be a leader yet"));
        let p = json!({"role": "chat", "model": "gemini"});
        let no = h.user("agents.choose", p).await.unwrap_err();
        assert!(no.message.contains("Gemini cannot be the chat yet"));
        assert_eq!(before["roles"][3]["able"], json!(["claude", "codex"]));
        let p = json!({"role": "worker", "model": "auto"});
        assert_eq!(h.ok("agents.choose", p).await, before);
    }

    #[tokio::test]
    async fn what_is_no_model_changes_nothing() {
        let h = Harness::new(true).await;
        let p = json!({"role": "leader", "model": "two words"});
        h.user("agents.choose", p).await.unwrap_err();
        assert!(!h.rt.config.home.join("config.json").exists());
    }
}
