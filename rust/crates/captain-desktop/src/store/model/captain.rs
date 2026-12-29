//! Quoll's own state: its line in the sidebar.

use super::unix_seconds;
use crate::{t, tf};
use serde::Deserialize;

/// Captain's status line in the sidebar: its pane is a real terminal, with no room of its own for
/// the model or the last checkpoint (V2-RUST §4.3, T3).
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Captain {
    pub mode: String,
    pub pending_turns: u64,
    pub last_checkpoint_at: Option<String>,
    pub run: Option<CaptainRun>,
    /// Model trial spend over the last 24 hours (§21.6), from `trial.presets`, not captain.status.
    #[serde(skip)]
    pub trial_spent_usd: Option<f64>,
    /// Everything Captain's runs cost, from `run.cost` (desktop dogfood #600): its current run
    /// counts only its own spend, so after a daemon restart resumes the session it starts near 0.
    #[serde(skip)]
    pub spent: Option<Spent>,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Spent {
    pub usd: f64,
    pub is_estimate: bool,
}

impl Captain {
    /// What to show as Captain's cost: all its runs when known, else its current run's.
    #[must_use]
    pub fn cost(&self) -> Option<(f64, bool)> {
        self.spent
            .map(|s| (s.usd, s.is_estimate))
            .or_else(|| {
                let r = self.run.as_ref()?;
                Some((r.cost_usd?, r.cost_is_estimate))
            })
            .filter(|(c, _)| *c > 0.0)
    }
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct CaptainRun {
    pub state: String,
    pub model: String,
    pub ctx_pct: Option<f64>,
    /// What Captain has spent (§8.3: "Captain 的花费在聊天标题"); its pane has no title of its own.
    pub cost_usd: Option<f64>,
    pub cost_is_estimate: bool,
}

impl Captain {
    /// `captain 💤 · opus · ctx 40% · $1.25 · checkpoint 3 分钟前`, as the TS TUI's header had it.
    #[must_use]
    pub fn label(&self, now_s: i64) -> String {
        self.parts(now_s).join(" · ")
    }

    /// The label's parts, so a narrow pane breaks the line between them, never inside one.
    #[must_use]
    pub fn parts(&self, now_s: i64) -> Vec<String> {
        if self.mode == "off" || self.mode.is_empty() {
            return vec![t!("Quoll ⚫ 未启动", "Quoll ⚫ not started").into()];
        }
        let state = self.run.as_ref().map_or("", |r| r.state.as_str());
        let busy = state == "working" || state == "starting" || self.pending_turns > 0;
        let mut parts: Vec<String> = Vec::new();
        if let Some(r) = &self.run {
            if !r.model.is_empty() {
                parts.push(r.model.clone());
            }
            if let Some(p) = r.ctx_pct {
                parts.push(format!("ctx {}%", p.round()));
            }
        }
        if let Some((c, est)) = self.cost() {
            parts.push(usd(c, est));
        }
        if let Some(at) = self.last_checkpoint_at.as_deref().and_then(unix_seconds) {
            parts.push(format!("checkpoint {}", ago(now_s - at)));
        }
        parts.insert(0, format!("Quoll {}", if busy { "🔄" } else { "💤" }));
        if let Some(spent) = self.trial_spent_usd.filter(|s| *s > 0.0) {
            parts.push(tf!("评测 24h {}", "evals 24h {}", usd(spent, false)));
        }
        parts
    }
}

/// `$1.25`, `~$0.042` for an estimate: the TUI's cost format.
#[must_use]
pub fn usd(amount: f64, estimate: bool) -> String {
    let s = if amount >= 100.0 {
        format!("{amount:.0}")
    } else if amount >= 0.1 {
        format!("{amount:.2}")
    } else {
        format!("{amount:.3}")
    };
    format!("{}${s}", if estimate { "~" } else { "" })
}

/// "3 分钟前" from seconds elapsed.
#[must_use]
pub fn ago(s: i64) -> String {
    let s = s.max(0);
    match s {
        0..60 => t!("刚刚", "just now").into(),
        60..3600 => tf!("{} 分钟前", "{} min ago", s / 60),
        3600..86_400 => tf!("{} 小时前", "{} h ago", s / 3600),
        _ => tf!("{} 天前", "{} d ago", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn captain_label_has_model_context_and_checkpoint() {
        use super::{Captain, CaptainRun, unix_seconds};
        let at = "2026-12-19T06:56:23.866Z";
        assert_eq!(unix_seconds(at), Some(1_797_663_383));
        let c = Captain {
            mode: "terminal".into(),
            pending_turns: 0,
            last_checkpoint_at: Some(at.into()),
            run: Some(CaptainRun {
                state: "idle".into(),
                model: "opus".into(),
                ctx_pct: Some(41.6),
                ..CaptainRun::default()
            }),
            trial_spent_usd: None,
            spent: None,
        };
        let now = 1_797_663_383 + 190;
        assert_eq!(
            c.label(now),
            "Quoll 💤 · opus · ctx 42% · checkpoint 3 分钟前"
        );
        assert_eq!(
            c.label(now - 180),
            "Quoll 💤 · opus · ctx 42% · checkpoint 刚刚"
        );
        // Trial spend over the last 24 hours (§21.6), only once something was spent.
        let mut spent = c.clone();
        spent.trial_spent_usd = Some(4.12);
        assert!(spent.label(now - 180).ends_with(" · 评测 24h $4.12"));
        spent.trial_spent_usd = Some(0.0);
        assert!(!spent.label(now - 180).contains("实验"));
        // §8.3: Captain's cost shows in its status line, from captain.status's run.
        let status: Captain = serde_json::from_value(serde_json::json!({
            "mode": "headless",
            "pendingTurns": 1,
            "lastCheckpointAt": null,
            "run": {"state": "working", "model": "opus", "ctxPct": null,
                    "costUsd": 1.254, "costIsEstimate": false},
        }))
        .unwrap();
        assert_eq!(status.label(now), "Quoll 🔄 · opus · $1.25");
        let mut est = status.clone();
        if let Some(r) = est.run.as_mut() {
            r.cost_usd = Some(0.0421);
            r.cost_is_estimate = true;
        }
        assert_eq!(est.label(now), "Quoll 🔄 · opus · ~$0.042");
        let mut none = status;
        if let Some(r) = none.run.as_mut() {
            r.cost_usd = Some(0.0);
        }
        assert_eq!(none.label(now), "Quoll 🔄 · opus");
        let off = Captain {
            mode: "off".into(),
            ..Captain::default()
        };
        assert_eq!(off.label(now), "Quoll ⚫ 未启动");
    }
}
