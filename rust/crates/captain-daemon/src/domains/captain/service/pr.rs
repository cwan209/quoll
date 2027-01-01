//! `captain.pr` (1.63): one thing the person asked for in so many words on one PR, done by the
//! daemon with their `gh` login. No task, no worker, no verifier (Luke 12/24: "Surely you don't
//! need opus to just approve a pr"). Whether they asked for it is Quoll's to judge, and what a merge needs is for
//! the repository to say; here is only what the merge has to wait for. It leaves a line in the chat.

use captain_adapters::ReplyLanguage;
use captain_core::domains::wiki::ArtifactListParams;
use captain_core::{CaptainMessage, CaptainMessageKind, Origin, Run, RunRole};
use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Captain;
use super::pr_begun::went_through;
pub(super) use super::pr_github::{Seen, conflict, gh, invalid, look, merge};
use super::pr_green::since;
use super::pr_stacked::pointed_at_main;
use super::recall::is_recalled;
use crate::clock::ms_from_iso;
use crate::domains::app_language::answer_in;
use crate::domains::captain::pr_words::{Action, is_pr};
use crate::domains::git::ship::is_offline;
use crate::domains::git::ship::push_to_pr::is_opened_by_us;
use crate::domains::sources::pace::PrMoved;
use crate::domains::subscriptions::own_words::remember;
use crate::run_control::short_id;

/// Starts the history row that says an order was carried out: `pr order <action> <url> <source>`.
pub(super) const DONE: &str = "pr order ";
/// An older order may have been overtaken by what happened since.
pub(super) const FRESH_MS: i64 = 2 * 60 * 60 * 1000;

/// The row of an order is written after the comment itself.
const TWICE_MS: i64 = 60 * 1000;

#[derive(Debug, Deserialize)]
pub struct PrOrder {
    pub url: String,
    pub action: Action,
    /// The person's words, as they wrote them.
    pub words: String,
    /// The comment or the label.
    pub text: Option<String>,
    /// Merge although the checks still run or failed, or the task is not checked: the person knows (1.115).
    #[serde(default)]
    pub anyway: bool,
}

/// The message or the card that an order rests on.
pub(super) struct Given {
    pub source: String,
    pub at: i64,
}

/// How the row of an answer to the card with the id `card` begins in the chat.
pub(super) fn row_of(card: &str) -> String {
    format!("Answer to your question {}:", short_id(card))
}

pub(super) fn spoken(m: &CaptainMessage, items: &[CaptainMessage]) -> bool {
    m.origin == Origin::User && m.kind == CaptainMessageKind::UserText && !is_recalled(items, &m.id)
}

/// `text` with runs of white space as one space: a shell argument loses the line breaks.
pub(super) fn squeezed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` as a Markdown quote.
fn quote(text: &str) -> String {
    let lines = text.lines().map(|l| format!("> {l}"));
    lines.collect::<Vec<_>>().join("\n")
}

/// The line in the chat, in Chinese or else in English.
fn line(action: Action, merged: bool, title: &str, url: &str, text: &str, zh: bool) -> String {
    let number = url.rsplit('/').next().unwrap_or_default();
    // Anybody can write a PR's title: it stays plain words inside the link.
    let title = title.replace(['[', ']', '`', '<', '>', '*', '\n', '\r'], " ");
    let link = format!("[#{number} {}]({url})", squeezed(&title));
    match (action, zh) {
        (Action::Approve, true) => format!("已 approve {link}"),
        (Action::Approve, false) => format!("Approved {link}"),
        (Action::Merge, true) if merged => format!("已合并 {link}"),
        (Action::Merge, false) if merged => format!("Merged {link}"),
        (Action::Merge, true) => format!("已让 GitHub 合并 {link}，还没合进去"),
        (Action::Merge, false) => format!("Asked GitHub to merge {link}; it is not merged yet"),
        (Action::Close, true) => format!("已关闭 {link}"),
        (Action::Close, false) => format!("Closed {link}"),
        (Action::Comment, true) => format!("已在 {link} 留言：\n\n{}", quote(text)),
        (Action::Comment, false) => format!("Commented on {link}:\n\n{}", quote(text)),
        (Action::Label, true) => format!("已给 {link} 加标签 `{text}`"),
        (Action::Label, false) => format!("Labelled {link} `{text}`"),
    }
}

/// The words of an order that has some: a comment or a label.
fn text_of(p: &PrOrder) -> Result<&str, CaptainError> {
    let text = p.text.as_deref().map(str::trim).unwrap_or_default();
    let needs_text = matches!(p.action, Action::Comment | Action::Label);
    if needs_text == text.is_empty() {
        return Err(invalid(
            "--text is the comment or the label, and only for those",
        ));
    }
    Ok(text)
}

impl Captain {
    pub async fn pr(&self, caller: Option<&str>, p: &PrOrder) -> Result<Value, CaptainError> {
        match self.carry_out(caller, p).await {
            Err(e) if is_offline(&e.body.message) => Err(self.when_back(p, e)),
            done => done,
        }
    }

    async fn carry_out(&self, caller: Option<&str>, p: &PrOrder) -> Result<Value, CaptainError> {
        let run = self.itself(caller, "only Quoll may pass on an order")?;
        if !is_pr(&p.url) {
            return Err(invalid("give the PR's full URL, https://…/pull/<number>"));
        }
        let text = text_of(p)?;
        let begun = self.pr_orders.lock().await;
        let heard = self.newest_said()?;
        let given = self.rests_on(&p.words)?;
        let seen = look(&p.url).await?;
        let own = self.opened(&p.url)?;
        let (action, url) = (p.action.name(), p.url.as_str());
        let order = format!("{DONE}{action} {url}");
        let row = format!("{order} {}", given.source);
        let done = match begun.at(&order) {
            Some(at) => went_through(p.action, url, &seen.state, text, at).await?,
            None => self.not_twice(&row, p, text).await?,
        };
        // GitHub takes comments on a PR that is over. An answer to a reviewer waited on its card while
        // the PR was merged, and was lost (real Claude, 12/26).
        if !done && seen.state != "OPEN" && p.action != Action::Comment {
            self.merge_green.over(url);
            let state = seen.state.to_lowercase();
            return Err(conflict(format!("this PR is already {state}")));
        }
        let seen = if !done && p.action == Action::Merge {
            self.ready_to_merge(p, &given, seen, own).await?
        } else {
            seen
        };
        if !done {
            self.nothing_new(heard.as_ref())?;
        }
        let seen = if !done && p.action == Action::Merge {
            Box::pin(self.out_of_draft(p, &given, seen, own)).await?
        } else {
            seen
        };
        begun.begin(&order, self.rt.clock.now_ms());
        let mut merged = done;
        match p.action {
            _ if done => {}
            Action::Merge => merged = self.merge_or_keep(p, &given, &seen, own).await?,
            Action::Approve => drop(gh(&["pr", "review", url, "--approve"]).await?),
            Action::Close => drop(gh(&["pr", "close", url]).await?),
            Action::Comment => {
                remember(&self.opts.home, text, self.rt.clock.now_ms());
                drop(gh(&["pr", "comment", url, &format!("--body={text}")]).await?);
            }
            Action::Label => {
                drop(gh(&["pr", "edit", url, &format!("--add-label={text}")]).await?);
            }
        }
        tracing::info!(
            action,
            url,
            source = given.source,
            done,
            "PR order carried out"
        );
        if matches!(p.action, Action::Merge | Action::Close) {
            self.merge_green.over(url);
            self.together.over(url);
            self.rt.bus.emit(&PrMoved);
        }
        self.close_cards_of(p, merged, text)?;
        self.note(&run.id, &row);
        begun.over(&order);
        let zh = answer_in(&p.words, self.reply_language()) == ReplyLanguage::Zh;
        let said = line(p.action, merged, &seen.title, url, text, zh);
        self.say(&run.id, &said)?;
        Ok(json!({ "url": url, "action": action, "said": said, "source": given.source }))
    }

    /// The PR of `p` once it can be merged, or why not yet. With `anyway` it waits only for the PR it stands on.
    async fn ready_to_merge(
        &self,
        p: &PrOrder,
        given: &Given,
        seen: Seen,
        own: bool,
    ) -> Result<Seen, CaptainError> {
        let url = p.url.as_str();
        let promised = self.when_done(url)?.filter(|_| !p.anyway);
        match &promised {
            Some(s) => self.ready_for(s, url, &seen.head_ref_oid).await?,
            None if p.anyway => {}
            None => self.wait_for_checks(p, given, &seen).await?,
        }
        let was_on = seen.base_ref_name.clone();
        let seen = pointed_at_main(url, seen, own).await?;
        if let Some(s) = promised.as_ref().filter(|_| seen.base_ref_name != was_on) {
            self.ready_for(s, url, &seen.head_ref_oid).await?;
        }
        if own && !p.anyway {
            self.tested_together(p, given, &seen).await?;
        }
        Ok(seen)
    }

    /// The person's message or answer to a card that has `words`, else their newest one. Whether it asks for what
    /// is done is Quoll's to judge (Luke, 12/31: "留给claude判断，claude不肯合就给我判断").
    pub(super) fn rests_on(&self, words: &str) -> Result<Given, CaptainError> {
        let (items, cards) = self.store.query(since)?;
        let words = squeezed(words);
        let typed = (items.iter())
            .filter(|m| {
                spoken(m, &items) && !cards.iter().any(|a| m.body.starts_with(&row_of(&a.id)))
            })
            .map(|m| (m.created_at.as_str(), m.id.as_str(), m.body.as_str()));
        let clicked = (cards.iter())
            .filter(|a| a.closed_by.as_deref() == Some("user"))
            .filter_map(|a| {
                Some((
                    a.answered_at.as_deref()?,
                    a.id.as_str(),
                    a.answer.as_deref()?,
                ))
            });
        let has = |text: &str| !words.is_empty() && squeezed(text).contains(&words);
        let found = typed
            .chain(clicked)
            .max_by_key(|(at, id, text)| (has(text), *at, *id));
        let now = self.rt.clock.now_ms();
        Ok(match found {
            Some((at, id, _)) => Given {
                source: id.to_owned(),
                at: ms_from_iso(at).unwrap_or(now),
            },
            None => Given {
                source: "chat".to_owned(),
                at: now,
            },
        })
    }

    /// An error when the comment `text` was posted for the same message of theirs: a command that is run
    /// once more must not say it twice. Else `false`: it is not done.
    async fn not_twice(&self, row: &str, p: &PrOrder, text: &str) -> Result<bool, CaptainError> {
        let (items, _) = self.store.query(since)?;
        let before = items.iter().rfind(|m| m.body == row);
        let Some(before) = before.filter(|_| p.action == Action::Comment) else {
            return Ok(false);
        };
        let at = ms_from_iso(&before.created_at).unwrap_or_default() - TWICE_MS;
        if went_through(p.action, &p.url, "", text, at).await? {
            return Err(conflict("these words stand on the PR already".to_owned()));
        }
        Ok(false)
    }

    /// The PRs the daemon opened for tasks.
    pub(super) fn own_prs(&self) -> Result<Vec<String>, CaptainError> {
        self.store.query(|c| {
            let mut own = Vec::new();
            for a in c.artifact_list(&ArtifactListParams {
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })? {
                if is_opened_by_us(c, &a)? {
                    own.push(a.ref_);
                }
            }
            Ok(own)
        })
    }

    pub(super) fn opened(&self, url: &str) -> Result<bool, CaptainError> {
        Ok(self.own_prs()?.iter().any(|u| u == url))
    }

    /// The chat agent's own run, when it is the caller.
    pub(super) fn itself(&self, caller: Option<&str>, no: &str) -> Result<Run, CaptainError> {
        let run = caller.map(|id| self.runs.get(id)).transpose()?;
        run.filter(|r| r.role == RunRole::Captain)
            .ok_or_else(|| CaptainError::new(ErrorCode::Forbidden, no))
    }
}
