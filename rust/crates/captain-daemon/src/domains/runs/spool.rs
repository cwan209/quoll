//! Hook signals `capi hook` spooled while the daemon was unreachable (§7.2 step 4; TS
//! `domains/runs/spool.ts`). A lost Stop would leave a drain waiting forever, so they are replayed
//! before reconciliation and before anything else is served.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use crate::clock::ms_from_iso;

/// One line of `<spool>/<runId>.jsonl`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpoolLine {
    pub run_id: String,
    pub event: String,
    pub payload: Value,
    pub at: String,
}

fn valid(l: &SpoolLine) -> bool {
    captain_protocol::Id::parse_kind(&l.run_id, captain_protocol::IdKind::Run).is_ok()
        && !l.event.is_empty()
        && l.event.len() <= 64
        && ms_from_iso(&l.at).is_some()
}

/// Files being read: a hook that writes meanwhile begins a new one.
const TAKEN: &str = "taken";

/// Every valid line in time order; the files are deleted afterwards. Torn or bad lines (a hook
/// killed mid-append) are skipped. A file that cannot be read now stays for the next time.
pub fn take_spool(dir: &Path) -> Vec<SpoolLine> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let has = |p: &Path, ext: &str| p.extension().is_some_and(|x| x == ext);
    let mut files: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    files.retain(|p| has(p, "jsonl") || has(p, TAKEN));
    let mut lines = Vec::new();
    for f in files {
        let taken = f.with_extension(TAKEN);
        // One left from before goes first; its newer file waits for the next time.
        if has(&f, "jsonl") && (taken.exists() || std::fs::rename(&f, &taken).is_err()) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&taken) else {
            continue;
        };
        for raw in text.lines().filter(|l| !l.trim().is_empty()) {
            match serde_json::from_str::<SpoolLine>(raw) {
                Ok(l) if valid(&l) => lines.push(l),
                _ => tracing::warn!(file = %f.display(), "bad spool line skipped"),
            }
        }
        let _ = std::fs::remove_file(&taken);
    }
    lines.sort_by(|a, b| a.at.cmp(&b.at));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_come_back_in_time_order_and_files_go() {
        let dir = tempfile::tempdir().unwrap();
        let a = r#"{"runId":"r_0000000000000000000000000000000a","event":"Stop","payload":{},"at":"2026-12-18T10:00:02.000Z"}"#;
        let b = r#"{"runId":"r_0000000000000000000000000000000b","event":"SessionStart","payload":{"x":1},"at":"2026-12-18T10:00:01.000Z"}"#;
        std::fs::write(dir.path().join("a.jsonl"), format!("{a}\n{{\"torn")).unwrap();
        std::fs::write(dir.path().join("b.jsonl"), format!("{b}\n")).unwrap();
        let lines = take_spool(dir.path());
        assert_eq!(
            lines.iter().map(|l| l.event.as_str()).collect::<Vec<_>>(),
            ["SessionStart", "Stop"]
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_file_left_half_read_goes_before_what_came_since() {
        let dir = tempfile::tempdir().unwrap();
        let line = |event: &str| {
            format!(
                r#"{{"runId":"r_0000000000000000000000000000000a","event":"{event}","payload":{{}},"at":"2026-12-18T10:00:02.000Z"}}"#
            )
        };
        std::fs::write(dir.path().join("a.taken"), line("Stop")).unwrap();
        std::fs::write(dir.path().join("a.jsonl"), line("SessionStart")).unwrap();
        let mut events: Vec<_> = take_spool(dir.path())
            .into_iter()
            .map(|l| l.event)
            .collect();
        events.extend(take_spool(dir.path()).into_iter().map(|l| l.event));
        assert_eq!(events, ["Stop", "SessionStart"]);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
