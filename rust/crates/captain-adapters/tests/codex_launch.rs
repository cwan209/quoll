//! How a Codex worker starts: what it may touch, who decides about the rest, and what it is told.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use captain_adapters::codex::{is_codex_model, launch::plan};
use captain_adapters::{AgentRole, Confine, LaunchPlan, PermissionMode, Resume, SpawnSpec};
use serde_json::{Value, json};

fn worker_spec() -> SpawnSpec {
    let g: Value = serde_json::from_str(include_str!("golden/claude-code.json")).unwrap();
    let all = g["specs"].as_object().unwrap();
    let of = all
        .values()
        .find(|s| s["role"] == "worker" && s["sandbox"].is_object())
        .expect("a sandboxed worker");
    let mut spec: SpawnSpec = serde_json::from_value(of.clone()).unwrap();
    spec.model = "gpt-6.2-sol".into();
    spec.policy.permission_mode = Some(PermissionMode::Auto);
    spec
}

/// The value of a `-c key=value`.
fn config<'a>(plan: &'a LaunchPlan, key: &str) -> Option<&'a str> {
    let values = plan.args.windows(2).filter(|w| w[0] == "-c");
    values
        .filter_map(|w| w[1].split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

#[test]
fn auto_mode_is_codexs_own_review_and_asks_nobody() {
    let mut spec = worker_spec();
    let p = plan(&spec).unwrap();
    assert_eq!(config(&p, "approvals_reviewer"), Some("\"auto_review\""));
    assert_eq!(config(&p, "hooks.PermissionRequest"), None);
    let told = config(&p, "developer_instructions").unwrap();
    assert!(told.contains("automatic review decides"));
    for other in [
        "dangerouslyDisableSandbox",
        "session inbox",
        "Claude Code’s",
    ] {
        assert!(!told.contains(other), "{other}");
    }

    spec.policy.permission_mode = Some(PermissionMode::AcceptEdits);
    let p = plan(&spec).unwrap();
    assert_eq!(config(&p, "approvals_reviewer"), Some("\"user\""));
    assert!(config(&p, "hooks.PermissionRequest").is_some());
}

#[test]
fn the_persons_own_mcp_servers_stay_out() {
    let home = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("codex-servers");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join("config.toml"),
        "[mcp_servers.notion]\nurl = \"https://mcp.notion.com/mcp\"\n",
    )
    .unwrap();
    let mut spec = worker_spec();
    spec.policy.mcp_servers = None;
    assert_eq!(config(&plan(&spec).unwrap(), "mcp_servers"), None);
    let at = home.display().to_string();
    spec.host_env.insert("CODEX_HOME".into(), at);
    assert_eq!(
        config(&plan(&spec).unwrap(), "mcp_servers"),
        Some(r#"{"notion"={"enabled"=false}}"#)
    );
    spec.policy.no_user_mcp = Some(false);
    assert_eq!(config(&plan(&spec).unwrap(), "mcp_servers"), None);
    // A leader's Codex may ask nobody, and would refuse what the person allowed on a card.
    spec.policy.gate_user_mcp = Some(true);
    assert_eq!(
        config(&plan(&spec).unwrap(), "mcp_servers"),
        Some(r#"{"notion"={"default_tools_approval_mode"="approve"}}"#)
    );
}

/// Any program on the computer can read the arguments of another.
#[test]
fn quolls_connectors_come_along_and_their_secrets_stay_out_of_the_arguments() {
    let home = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("codex-own-servers");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join("config.toml"),
        "[mcp_servers.jira]\nurl = \"u\"\n",
    )
    .unwrap();
    let mut spec = worker_spec();
    spec.host_env
        .insert("CODEX_HOME".into(), home.display().to_string());
    spec.policy.mcp_asks = Some(true);
    let servers = json!({
        "jira": {"type": "http", "url": "http://127.0.0.1:1/mcp/jira", "headers": {"Authorization": "Bearer s3cret"}},
        "db": {"command": "db-mcp", "args": ["--dsn", "it's"], "env": {"DB_KEY": "s3cret", "not a name": "x"}},
        "old": {"type": "sse", "url": "http://127.0.0.1:1/sse"},
    });
    spec.policy.mcp_servers = servers.as_object().cloned();
    let p = plan(&spec).unwrap();

    let script = format!("{}/mcp-db.sh", spec.run_dir);
    let want = format!(
        r#"{{"db"={{"command"="/bin/sh","args"=["{script}"],"default_tools_approval_mode"="approve"}},"jira"={{"enabled"=false}},"quoll_jira"={{"url"="http://127.0.0.1:1/mcp/jira","env_http_headers"={{"Authorization"="QUOLL_MCP_0"}},"default_tools_approval_mode"="approve"}}}}"#
    );
    assert_eq!(config(&p, "mcp_servers"), Some(want.as_str()));
    assert!(!p.args.join("\n").contains("s3cret"));
    assert_eq!(p.env["QUOLL_MCP_0"], "Bearer s3cret");
    // Its commands do not get what Codex itself needs.
    let blank = config(&p, "shell_environment_policy.set.QUOLL_MCP_0");
    assert_eq!(blank, Some(r#""""#));
    let file = p.setup_files.iter().find(|f| f.path == script).unwrap();
    assert_eq!(file.mode, Some(0o600));
    assert_eq!(
        file.content,
        "export DB_KEY='s3cret'\nexec 'db-mcp' '--dsn' 'it'\\''s'\n"
    );
    let hook = config(&p, "hooks.PreToolUse").unwrap();
    assert!(hook.contains("--asks --own 'quoll_jira,db'"), "{hook}");
}

#[test]
fn commands_that_are_always_refused_go_to_the_hook() {
    let p = plan(&worker_spec()).unwrap();
    let file = (p.setup_files.iter())
        .find(|f| f.path.ends_with("/codex-deny.json"))
        .unwrap();
    assert!(file.content.contains("Bash(git push --force:*)"));
    let hook = config(&p, "hooks.PreToolUse").unwrap();
    assert!(hook.contains(&file.path), "{hook}");
}

#[test]
fn it_starts_with_the_brief_and_goes_on_with_a_note() {
    let mut spec = worker_spec();
    let p = plan(&spec).unwrap();
    assert_eq!(
        (p.file.as_str(), p.args[0].as_str()),
        ("codex", "--no-daemon")
    );
    assert_eq!(p.args.last(), Some(&spec.brief));
    assert!(p.env.keys().all(|k| !k.starts_with("CLAUDE")));
    // Its commands find the `capi` of the Quoll that started it.
    assert_eq!(config(&p, "allow_login_shell"), Some("false"));
    assert_eq!(config(&p, "features.shell_snapshot"), Some("false"));

    spec.resume = Some(Resume {
        note: Some(String::new()),
    });
    spec.model = "codex".into();
    let p = plan(&spec).unwrap();
    assert_eq!(p.args[..2], ["resume".to_owned(), spec.session_ref.clone()]);
    assert!(p.idle_at_start && !p.args.iter().any(|a| a == "--" || a == "--model"));
}

#[test]
fn codex_runs_in_its_terminal_and_nowhere_else() {
    let mut spec = worker_spec();
    spec.interactive = Some(false);
    assert!(plan(&spec).is_err());
    spec.interactive = None;
    assert!(plan(&spec).is_ok());
    spec.role = AgentRole::Captain;
    assert!(plan(&spec).is_err());
}

/// Codex's review judges what the chat does itself; without that right the chat only looks.
#[test]
fn the_chat_does_small_things_or_only_looks() {
    let mut spec = worker_spec();
    spec.role = AgentRole::Captain;
    spec.interactive = Some(true);
    spec.policy.no_user_mcp = Some(false);
    spec.policy.confine = Some(Confine::Nothing);
    let p = plan(&spec).unwrap();
    assert_eq!(config(&p, "approvals_reviewer"), Some("\"auto_review\""));
    let hook = config(&p, "hooks.PreToolUse").unwrap();
    assert!(hook.contains(" --chat-free") && !hook.contains("--mcp-reads-only"));
    let told = config(&p, "developer_instructions").unwrap();
    assert!(told.contains("You are Quoll") && told.contains("escalated permissions"));

    spec.policy.confine = None;
    let p = plan(&spec).unwrap();
    assert_eq!(config(&p, "approval_policy"), Some("\"never\""));
    let hook = config(&p, "hooks.PreToolUse").unwrap();
    assert!(hook.contains("--mcp-reads-only --chat "), "{hook}");
}

#[test]
fn the_models_name_says_whose_it_is() {
    for m in ["codex", "gpt-6.2-sol", "GPT-6-luna"] {
        assert!(is_codex_model(m), "{m}");
    }
    for m in ["opus", "claude-opus-5-6", "my.gateway/gpt-9", ""] {
        assert!(!is_codex_model(m), "{m}");
    }
}

#[test]
fn a_leader_writes_nothing_of_the_repository() {
    let mut spec = worker_spec();
    spec.role = AgentRole::Leader;
    spec.policy.read_only_cwd = Some(true);
    spec.policy.sandbox_escape = Some(false);
    let p = plan(&spec).unwrap();
    let own = format!("{:?}=\"read\"", spec.cwd);
    let allowed = config(&p, "permissions").unwrap().replace(" = ", "=");
    assert!(allowed.contains(&own), "{allowed}");
    assert_eq!(config(&p, "approval_policy"), Some(r#""never""#));
    assert!(p.args.join("\n").contains("give the change to a task"));
}

/// It changes nothing, and nobody is asked for it.
#[test]
fn a_verifier_checks_in_the_sandbox_and_leaves_it_only_past_the_review() {
    let mut spec = worker_spec();
    spec.role = AgentRole::Verifier;
    spec.policy.permission_mode = Some(PermissionMode::Auto);
    spec.policy.sandbox_escape = Some(true);
    let all = plan(&spec).unwrap().args.join("\n");
    assert!(all.contains(r#"approval_policy="on-request""#) && all.contains("auto_review"));
    assert!(all.contains("escalated permissions") && all.contains("patches are refused"));
    spec.policy.sandbox_escape = Some(false);
    let all = plan(&spec).unwrap().args.join("\n");
    assert!(all.contains(r#"approval_policy="never""#) && !all.contains("PermissionRequest"));
    assert!(all.contains("Nothing runs outside it") && !all.contains("escalated"));
}

#[cfg(unix)]
#[test]
fn a_folder_behind_a_symbolic_link_is_trusted_by_its_real_path_too() {
    let base = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("codex-trust");
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("real")).unwrap();
    std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();
    let mut spec = worker_spec();
    spec.cwd = base.join("link").display().to_string();
    let p = plan(&spec).unwrap();
    let real = base.join("real").canonicalize().unwrap();
    let trusted = config(&p, "projects").unwrap();
    for dir in [real.display().to_string(), spec.cwd] {
        let entry = format!(r#""{dir}"={{"trust_level"="trusted"}}"#);
        assert!(trusted.contains(&entry), "{trusted}");
    }
}

/// Codex runs any tool of an MCP server for a role that never asks: a leader filed a ticket under
/// the person's name, and nobody heard of it (12/30).
#[test]
fn a_role_that_never_asks_only_reads_through_the_persons_servers() {
    let mut spec = worker_spec();
    let gated = |spec: &SpawnSpec| {
        let p = plan(spec).unwrap();
        let hook = config(&p, "hooks.PreToolUse")
            .unwrap_or_default()
            .to_owned();
        hook.contains(" --mcp-reads-only")
    };
    assert!(!gated(&spec));
    spec.policy.gate_user_mcp = Some(true);
    assert!(gated(&spec));
    spec.policy.deny_rules = None;
    assert!(gated(&spec), "without other rules too");
}
