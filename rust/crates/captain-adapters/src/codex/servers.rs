//! The MCP servers of a Codex run. Those of the person's own Codex a worker does not get, as with
//! Claude: they act with the person's accounts. Codex has no switch for all of them, only one for
//! each, by name. Those Quoll gives the run (its connectors, and the ones in config.json) come as
//! `-c` values, which any program on the computer can list: what is secret in them goes elsewhere.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use super::toml::{array, string, table};
use crate::claude_code::settings::shell_quote;
use crate::types::{SetupFile, SpawnSpec};

/// Before the name of a server of Quoll's that the person has one of too.
pub(super) const OURS: &str = "quoll_";

/// What a run gets of MCP servers.
#[derive(Debug, Default)]
pub(super) struct Servers {
    /// `-c` values.
    pub(super) config: Vec<String>,
    /// For Codex itself; its commands get each of them empty.
    pub(super) env: BTreeMap<String, String>,
    pub(super) files: Vec<SetupFile>,
    /// Quoll's own, by the names they have in Codex.
    pub(super) own: Vec<String>,
}

/// The files Codex reads servers from: the person's, and the repository's.
fn files(host_env: &BTreeMap<String, String>, cwd: &str) -> [Option<PathBuf>; 2] {
    let var = |k: &str| host_env.get(k).filter(|v| !v.is_empty()).map(Path::new);
    let home = var("CODEX_HOME")
        .map(Path::to_owned)
        .or_else(|| var("HOME").map(|h| h.join(".codex")));
    [
        home.map(|h| h.join("config.toml")),
        Some(Path::new(cwd).join(".codex/config.toml")),
    ]
}

/// The first key of a dotted TOML key, and what follows it.
fn key(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    if let Some(rest) = s.strip_prefix('\'') {
        let (k, rest) = rest.split_once('\'')?;
        return Some((k.to_owned(), rest));
    }
    if s.starts_with('"') {
        let mut one = serde_json::Deserializer::from_str(s).into_iter::<String>();
        let k = one.next()?.ok()?;
        return Some((k, &s[one.byte_offset()..]));
    }
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .unwrap_or(s.len());
    (end > 0).then(|| (s[..end].to_owned(), &s[end..]))
}

/// The servers a config names, in a `[mcp_servers.name]` as Codex writes it, or a key like it.
fn named(config: &str) -> impl Iterator<Item = String> {
    let mut inside = false;
    config.lines().filter_map(move |line| {
        let line = line.trim_start();
        let header = line.strip_prefix('[');
        if inside && header.is_none() {
            return key(line)
                .filter(|(_, rest)| rest.trim_start().starts_with(['=', '.']))
                .map(|(k, _)| k);
        }
        let (table, rest) = key(header.unwrap_or(line))?;
        inside = header.is_some() && table == "mcp_servers" && rest.trim_start().starts_with(']');
        if table != "mcp_servers" {
            return None;
        }
        key(rest.trim_start().strip_prefix('.')?).map(|(k, _)| k)
    })
}

/// The servers of the person's Codex and of the repository's.
fn theirs(host_env: &BTreeMap<String, String>, cwd: &str) -> BTreeSet<String> {
    files(host_env, cwd)
        .into_iter()
        .flatten()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .flat_map(|text| named(&text).collect::<Vec<_>>())
        .collect()
}

fn off() -> String {
    table([("enabled", "false".to_owned())])
}

pub(super) fn all_off(host_env: &BTreeMap<String, String>, cwd: &str) -> Option<String> {
    let names = theirs(host_env, cwd);
    (!names.is_empty()).then(|| {
        let off = names.iter().map(|n| (n, off()));
        format!("mcp_servers={}", table(off))
    })
}

/// Codex takes no other names.
fn plain_name(name: &str) -> String {
    let ok = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    name.replace(|c| !ok(c), "_")
}

/// Codex asks about nothing that Quoll's hook or its proxy looks at: where it may not ask it refuses
/// a call that the person just allowed on a card, and elsewhere its review could.
fn approved() -> (&'static str, String) {
    ("default_tools_approval_mode", string("approve"))
}

/// Every server the person or the repository set up switched off, unless they are let in, and
/// Quoll's own added. `gated`: Quoll's hook looks at every change through theirs.
pub(super) fn servers(spec: &SpawnSpec, gated: bool) -> Servers {
    let p = &spec.policy;
    let theirs = theirs(&spec.host_env, &spec.cwd);
    let mut out = Servers::default();
    let mut all: BTreeMap<String, String> = BTreeMap::new();
    if p.no_user_mcp != Some(false) {
        all.extend(theirs.iter().map(|n| (n.clone(), off())));
    } else if gated {
        all.extend(theirs.iter().map(|n| (n.clone(), table([approved()]))));
    }
    for (name, def) in p.mcp_servers.iter().flatten() {
        // One of the same name would be mixed with theirs, key by key.
        let mut id = plain_name(name);
        while theirs.contains(&id) || all.contains_key(&id) {
            id = format!("{OURS}{id}");
        }
        if let Some(value) = def.as_object().and_then(|d| {
            let mut keys = reached(spec, &id, d, &mut out)?;
            keys.push(approved());
            Some(table(keys))
        }) {
            all.insert(id.clone(), value);
            out.own.push(id);
        }
    }
    if !all.is_empty() {
        out.config.push(format!("mcp_servers={}", table(all)));
    }
    let blank = out.env.keys();
    let blank = blank.map(|k| format!("shell_environment_policy.set.{k}=\"\""));
    out.config.extend(blank);
    out
}

/// How Codex reaches the server `def`, which is written for Claude. `None`: it cannot (SSE).
fn reached(
    spec: &SpawnSpec,
    id: &str,
    def: &Map<String, Value>,
    out: &mut Servers,
) -> Option<Vec<(&'static str, String)>> {
    let text = |k: &str| def.get(k).and_then(Value::as_str);
    if let Some(command) = text("command") {
        let path = format!("{}/mcp-{id}.sh", spec.run_dir);
        out.files.push(SetupFile {
            path: path.clone(),
            content: script(command, def),
            mode: Some(0o600),
        });
        return Some(vec![
            ("command", string("/bin/sh")),
            ("args", array([string(&path)])),
        ]);
    }
    let url = text("url").filter(|_| text("type") != Some("sse"))?;
    let mut headers = Vec::new();
    for (header, value) in def.get("headers").and_then(Value::as_object)? {
        let var = format!("QUOLL_MCP_{}", out.env.len());
        headers.push((header, string(&var)));
        out.env.insert(var, value.as_str()?.to_owned());
    }
    Some(vec![
        ("url", string(url)),
        ("env_http_headers", table(headers)),
    ])
}

/// Starts a server with its own variables, as only this run may read them.
fn script(command: &str, def: &Map<String, Value>) -> String {
    let mut out = String::new();
    for (k, v) in def
        .get("env")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
    {
        let name = !k.is_empty() && plain_name(k) == *k && !k.contains('-');
        if let Some(v) = v.as_str().filter(|_| name) {
            out.extend(["export ", k, "=", &shell_quote(v), "\n"]);
        }
    }
    let args = def.get("args").and_then(Value::as_array);
    let args = args.into_iter().flatten().filter_map(Value::as_str);
    let words: Vec<String> = std::iter::once(command)
        .chain(args)
        .map(shell_quote)
        .collect();
    format!("{out}exec {}\n", words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_server_is_found_however_it_is_written() {
        let config = r#"
model = "gpt-6.2-sol"
[mcp_servers.notion]
url = "https://mcp.notion.com/mcp"
[mcp_servers.notion.http_headers]
X = "1"
[ mcp_servers . "my \"own\" server" ]
command = "x"
[mcp_servers.'a.b'] # mine
[mcp_servers]
inline = { command = "y" }
dotted.command = "z"
[tools]
command = "none"
mcp_servers_of = 1
"#;
        let mut names: Vec<_> = named(config).collect();
        names.dedup();
        assert_eq!(
            names,
            ["notion", "my \"own\" server", "a.b", "inline", "dotted"]
        );
        let top: Vec<_> = named("mcp_servers.one.url = \"x\"").collect();
        assert_eq!(top, ["one"]);
    }
}
