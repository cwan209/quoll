//! `captain.pr` (1.63): one thing the person asked for in so many words on one PR, done by the
//! daemon with their `gh` login. No task, no worker, no verifier (Luke 12/24: "Surely you don't
//! need opus to just approve a pr"). It rests on their own message or on their answer to a card
//! that names the PR ([`refusal`]), once per message, and leaves a line in the chat.

use std::collections::{BTreeMap, BTreeSet};

use captain_adapters::ReplyLanguage;
use captain_core::domains::wiki::ArtifactListParams;
use captain_core::{
    Ask, AskListParams, AskState, CaptainHistoryParams, CaptainMessage, Run, RunRole,
};
use captain_protocol::{CaptainError, ErrorCode};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Captain;
use super::pr_after::{after_checks, as_corrected, waits_for_checks};
use super::pr_begun::went_through;
use super::pr_changed::standing;
use super::pr_github::open_prs;
pub(super) use super::pr_github::{Seen, conflict, gh, invalid, look, merge};
use super::pr_green::since;
use super::pr_grew::grew;
use super::pr_meanwhile::GREW;
use super::pr_mended::{Wish, met, wish};
use super::pr_order::{Names, order};
pub(super) use super::pr_order::{is_used, row_of, spoken};
use super::pr_solved::says_nothing;
use super::pr_stacked::pointed_at_main;
use super::pr_when_done::Standing;
use crate::clock::ms_from_iso;
use crate::domains::app_language::answer_in;
use crate::domains::captain::pr_words::{
    Action, NOT_YOURS, is_pr, promises_to_solve, says_to_solve,
};
use crate::domains::git::ship::is_offline;
use crate::domains::git::ship::pr_buttons::repo_of;
use crate::domains::git::ship::push_to_pr::{is_opened_by_us, went_by_us};
use crate::domains::sources::pace::PrMoved;
use crate::domains::sources::pr_checks::{is_over, sees_only};
use crate::domains::subscriptions::own_words::remember;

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
}

/// What an order rests on.
pub(super) struct Given {
    /// The message or the card.
    pub source: String,
    pub at: i64,
    /// Whether it says to solve conflicts first.
    pub solves: bool,
    /// Nothing is said about conflicts, neither by them nor on the card (`pr_solved.rs`).
    pub unsaid: bool,
    /// Their words, when they ask for it once the checks have passed.
    pub condition: Option<String>,
    /// The change they wanted in it before.
    pub wish: Option<Wish>,
    /// The PR's newest commit, when it is the change they wanted before the merge and was read as that.
    pub as_told: Option<String>,
}

impl Given {
    /// One that only the small model read, for what is no merge.
    pub fn plain(source: String, at: i64) -> Self {
        Self {
            source,
            at,
            solves: false,
            unsaid: false,
            condition: None,
            wish: None,
            as_told: None,
        }
    }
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

/// "都合了吧" under a list with a colleague's PR in it: each time a card asked about that one too, 6 of 6 (real
/// Claude, 12/27). One line does, and costs the person nothing.
const LEAVE_IT: &str = "leave this one open and ask nothing, on no card: say in one line of your reply that it stays open, whose it is, and that they only have to write its number (\"merge #5\") to have it merged too. When they do, run this again with those words";

/// How Captain asks for `p` on a card whose answer then counts.
pub(super) fn card_hint(p: &PrOrder) -> String {
    let (verb, url) = (p.action.name(), &p.url);
    let (question, more) = match p.action {
        Action::Comment => (format!("Comment on {url}: <the full comment>"), true),
        Action::Label => (format!("Label {url} <the label>?"), true),
        _ => (format!("{verb} {url}?"), false),
    };
    let text = if more { " and the same --text" } else { "" };
    // Without this the chat agent blamed the draft and sent the person to GitHub (12/24).
    let draft = if p.action == Action::Merge {
        ". This is the only reason: that a PR Quoll opened is a draft is none, so never send them to GitHub to mark it ready. When they say it again, run this again"
    } else {
        ""
    };
    // Refused for "Rosa 点头，合吧", it asked only "合并 #1 吗？": one careless tap would have merged
    // what still waited for Rosa (real Claude, 12/26).
    let waits = if more {
        ""
    } else {
        "when their words wait for somebody, a day or a change, ask nothing now: say in one line what you wait for, and do it when they say that it has come. When you do need a card, its first sentence names what is still open (\"Rosa has not agreed yet. Merge #2 all the same?\"). Otherwise "
    };
    // One card for five PRs was refused after the click (real Claude, 12/25).
    let several = if more {
        ""
    } else {
        ". For several PRs one card will do when its first sentence only asks, with how many or the number of each (\"Merge #2 and #3?\"), the full URL of every one follows (you may say a few words about each there), and a choice only says what to do (\"Merge both\", \"Merge #2 and #3\", \"Merge #2\"): then run this once for each. When they want conflicts solved on the way, let the card say so (\"If there are conflicts, I resolve them first, without asking you again.\"): their click then holds after that too"
    };
    // Refused once, it warned before the next two orders that "the command may ask again" (real
    // Claude, 12/26).
    let quiet = ". The card says all they need: no word in the chat about this command or its refusal, now or at a later order (\"it may ask you again\" is nothing they can use)";
    format!(
        "{waits}ask them on a card that names the PR: `capi ask create \"{question}\" --route-to user --options \"{verb}\" --options \"Leave it\"` (in their language), then run this again with their answer as --words{text}{draft}{several}{quiet}"
    )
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

    pub(super) async fn look_and_do(
        &self,
        caller: Option<&str>,
        p: &PrOrder,
        anew: bool,
    ) -> Result<Value, CaptainError> {
        let run = self.itself(caller, "only Quoll may pass on an order")?;
        if !is_pr(&p.url) {
            return Err(invalid("give the PR's full URL, https://…/pull/<number>"));
        }
        let text = text_of(p)?;
        let begun = self.pr_orders.lock().await;
        let heard = self.newest_said()?;
        // An order given now goes first: those words are newer.
        let (mut given, standing) = self.any_order(p, anew).await?;
        let seen = look(&p.url).await?;
        if p.action == Action::Merge && standing.is_none() {
            self.wait_as_asked(p, &mut given, &seen).await?;
        }
        let own = self.opened(&p.url)?;
        given.unsaid = self.still_unsaid(p, &given)?;
        let source = given.source.as_str();
        let (action, url) = (p.action.name(), p.url.as_str());
        let row = format!("{DONE}{action} {url} {source}");
        let done = match begun.at(&row) {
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
        let as_told = given.as_told.as_ref() == Some(&seen.head_ref_oid);
        let wish = given.wish.as_ref().filter(|_| !done && !as_told);
        met(&self.opts.home, p, &seen, (wish, &self.remarks_shown)).await?;
        if let Some(said) = given.condition.as_ref().filter(|_| !done) {
            // A run of the checks that began since the last look went unseen for minutes, and so did
            // its end (real Claude, 12/26).
            let words = format!("{said} {}", p.words);
            if self.merge_green.keep(url, &given, &words) {
                self.rt.bus.emit(&PrMoved);
                self.first_read(url).await?;
            }
            self.passed_as_asked(url, &seen)?;
        }
        if let (Some(s), false) = (&standing, done) {
            self.ready_for(s, url, &seen.head_ref_oid).await?;
        }
        let was_on = seen.base_ref_name.clone();
        let seen = if !done && p.action == Action::Merge {
            pointed_at_main(url, seen, own).await?
        } else {
            seen
        };
        if let Some(s) = standing.as_ref().filter(|_| seen.base_ref_name != was_on) {
            self.ready_for(s, url, &seen.head_ref_oid).await?;
        }
        let judged = !done
            && !as_told
            && standing.is_none()
            && matches!(p.action, Action::Merge | Action::Approve);
        if judged
            && self.grew_since(url, &seen, (&given, own)).await?
            && !self.only_solved(p, &given, &seen).await?
        {
            return Err(conflict(GREW.to_owned()).with_hint(card_hint(p)));
        }
        if !done {
            self.nothing_new(heard.as_ref())?;
            if own && p.action == Action::Merge {
                self.tested_together(p, &given, &seen).await?;
                self.nothing_new(heard.as_ref())?;
            }
        }
        begun.begin(&row, self.rt.clock.now_ms());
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
        tracing::info!(action, url, source, done, "PR order carried out");
        if matches!(p.action, Action::Merge | Action::Close) {
            self.merge_green.over(url);
            self.together.over(url);
            self.rt.bus.emit(&PrMoved);
        }
        self.close_cards_of(p, merged, text)?;
        self.note(&run.id, &row);
        begun.over(&row);
        let zh = answer_in(&p.words, self.reply_language()) == ReplyLanguage::Zh;
        let said = line(p.action, merged, &seen.title, url, text, zh);
        self.say(&run.id, &said)?;
        Ok(json!({ "url": url, "action": action, "said": said, "source": source }))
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

    /// The order for `p`, also one that only the small model finds. That one reads as well what was changed
    /// in the PR since, when they asked for a change after the order.
    async fn any_order(
        &self,
        p: &PrOrder,
        anew: bool,
    ) -> Result<(Given, Option<Standing>), CaptainError> {
        if p.action == Action::Comment {
            // Quoll words a comment itself and is told to write none unasked: comparing it with what
            // they wrote refused "tell Ana it's fixed" (Luke, 12/31).
            let source = self.newest_said()?.unwrap_or_else(|| "chat".to_owned());
            return Ok((Given::plain(source, self.rt.clock.now_ms()), None));
        }
        let no = match self.known_order(p).await {
            Ok(_) if anew => CaptainError::new(ErrorCode::Forbidden, GREW),
            Ok((given, None)) => {
                let (items, _) = self.store.query(since)?;
                let later = p.action == Action::Merge
                    && standing(&items, &p.url).is_some_and(|(at, _)| at >= given.at);
                if !later {
                    return Ok((given, None));
                }
                let no = "Not done: they wanted a change in it after that.";
                CaptainError::new(ErrorCode::Forbidden, no).with_hint(card_hint(p))
            }
            Ok(found) => return Ok(found),
            Err(no) => no,
        };
        Ok((self.second_look(p, no).await?, None))
    }

    /// The order for `p` that the patterns know, or one that was kept.
    async fn known_order(&self, p: &PrOrder) -> Result<(Given, Option<Standing>), CaptainError> {
        match self.ordered(p).await {
            Ok(given) => Ok((given, None)),
            Err(no) => match (self.kept_green(p)?, self.standing_order(p)?) {
                (Some(given), _) => Ok((given, None)),
                (None, Some(s)) => Ok((s.given(), Some(s))),
                (None, None) => Err(no),
            },
        }
    }

    /// The promise to merge it once it is done (`pr_promised.rs`).
    pub(super) fn standing_order(&self, p: &PrOrder) -> Result<Option<Standing>, CaptainError> {
        if p.action != Action::Merge {
            return Ok(None);
        }
        let words = squeezed(&p.words);
        let found = self.when_done(&p.url)?;
        let asked = found.filter(|s| !words.is_empty() && squeezed(&s.words).contains(&words));
        match asked.as_ref().and_then(|s| s.against.first()) {
            Some(later) => Err(CaptainError::new(
                ErrorCode::Forbidden,
                format!(
                    "Not done: they wrote since: {later}. If that is or may be about this task, ask them on a card. Only when it is plainly about something else, say so with `capi captain merge-when-done <task> --not-about '<those words>'`, then run this again"
                ),
            )),
            None => Ok(asked),
        }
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

    /// The titles of the `open` PRs, each with the one of its task, which is what the person sees all
    /// day ("网站合了吧" for "重做网站首页", whose PR has an English title). With those of Quoll's open
    /// PRs in other repositories: a word that is in two of them names neither.
    pub(super) fn with_task_titles(
        &self,
        open: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, CaptainError> {
        self.store.query(|c| {
            let prs = c.artifact_list(&ArtifactListParams {
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })?;
            let mut titles = open.clone();
            for a in prs.iter().filter(|a| a.created_by == "system") {
                let here = repo_of(&a.ref_) == open.keys().next().and_then(|u| repo_of(u));
                if here && !open.contains_key(&a.ref_) || !here && is_over(c, &a.ref_)? {
                    continue;
                }
                let task = c.task_get(&a.task_id)?.task.task.title;
                let title = titles.entry(a.ref_.clone()).or_default();
                title.push('\n');
                title.push_str(&task);
            }
            Ok(titles)
        })
    }

    /// Whether work came after the person's words. A solved conflict they asked for is none, on their
    /// own PR as well when Quoll put it there.
    async fn grew_since(
        &self,
        url: &str,
        seen: &Seen,
        (given, own): (&Given, bool),
    ) -> Result<bool, CaptainError> {
        let ours = own || went_by_us(&self.opts.home, &seen.head_ref_oid);
        grew(&self.opts.home, url, seen, (given.at, given.solves && ours)).await
    }

    pub(super) fn opened(&self, url: &str) -> Result<bool, CaptainError> {
        Ok(self.own_prs()?.iter().any(|u| u == url))
    }

    /// Whether a task has a PR in the repository of the one at `url`.
    pub(super) fn works_in(&self, url: &str) -> Result<bool, CaptainError> {
        let prs = self.store.query(|c| {
            c.artifact_list(&ArtifactListParams {
                kind: Some("pr".into()),
                ..ArtifactListParams::default()
            })
        })?;
        let mut of_tasks = prs.iter().filter(|a| a.created_by == "system");
        Ok(repo_of(url).is_some_and(|r| of_tasks.any(|a| repo_of(&a.ref_) == Some(r))))
    }

    /// The chat agent's own run, when it is the caller.
    pub(super) fn itself(&self, caller: Option<&str>, no: &str) -> Result<Run, CaptainError> {
        let run = caller.map(|id| self.runs.get(id)).transpose()?;
        run.filter(|r| r.role == RunRole::Captain)
            .ok_or_else(|| CaptainError::new(ErrorCode::Forbidden, no))
    }

    /// Which message or card asks for `p`, and what is open with its titles. What cannot be undone is
    /// judged with everything known at once: without the list of Quoll's own PRs, "都合了吧" was taken to
    /// mean a colleague's too, and nobody asked again with it (real Claude, 12/27).
    async fn judged(
        &self,
        rows: &[CaptainMessage],
        cards: &[Ask],
        p: &PrOrder,
        now: i64,
    ) -> Result<(Result<String, String>, Names), CaptainError> {
        let mut names = Names::default();
        if !matches!(p.action, Action::Merge | Action::Close) {
            let nothing = (&names.0, &names.1);
            let found = order(rows, cards, p, now, nothing, (&BTreeSet::new(), false));
            if found.is_ok() {
                return Ok((found, names));
            }
        }
        let alone = self.store.query(|c| sees_only(c, &p.url))?;
        // Only of a repository Quoll works in: its name alone does not say whose it is.
        if alone || self.works_in(&p.url)? {
            let open = open_prs(&p.url).await.unwrap_or_default();
            let titles = self.with_task_titles(&open)?;
            names = (open, titles);
        }
        let own = self.own_prs()?.into_iter().collect();
        let found = order(rows, cards, p, now, (&names.0, &names.1), (&own, alone));
        Ok((found, names))
    }

    /// The person's message or card that asks for `p`, when they wrote it, whether it says to solve
    /// conflicts first, and its words when they ask for it once the checks have passed.
    async fn ordered(&self, p: &PrOrder) -> Result<Given, CaptainError> {
        let mut page = self.history(&CaptainHistoryParams {
            cursor: None,
            limit: Some(200),
        })?;
        let answered = AskListParams {
            state: Some(AskState::Answered),
            route_to: Some("user".into()),
            ..AskListParams::default()
        };
        let mut cards = self.store.query(|c| c.ask_all(&answered))?;
        let right = as_corrected(&mut page.items, p);
        let p = right.as_ref().unwrap_or(p);
        let after = after_checks(&mut page.items, &mut cards, p);
        let p = after.as_ref().map_or(p, |a| &a.order);
        let now = self.rt.clock.now_ms();
        let (found, names) = self.judged(&page.items, &cards, p, now).await?;
        let id = found.map_err(|why| {
            let hint = if why == NOT_YOURS {
                LEAVE_IT.to_owned()
            } else {
                card_hint(p)
            };
            CaptainError::new(ErrorCode::Forbidden, format!("Not done: {why}.")).with_hint(hint)
        })?;
        let message = page.items.iter().find(|m| m.id == id);
        let card = cards.iter().find(|a| a.id == id);
        let at = message
            .map(|m| m.created_at.as_str())
            .or_else(|| card.and_then(|a| a.answered_at.as_deref()));
        let said = message
            .map(|m| m.body.as_str())
            .or_else(|| card.and_then(|a| a.answer.as_deref()));
        let at = at.and_then(ms_from_iso).unwrap_or_default();
        let solves = said.is_some_and(says_to_solve)
            || (message.is_none() && card.is_some_and(|a| promises_to_solve(&a.body)));
        let unsaid = says_nothing(said, card);
        let wish = wish(&page.items, &id, &p.url, (&names.0, &names.1));
        // Only what they said later without one is free of it.
        let condition = (after
            .filter(|a| a.source == id || at <= a.at)
            .map(|a| a.said))
        .or_else(|| card.and_then(waits_for_checks));
        Ok(Given {
            as_told: None,
            wish,
            source: id,
            at,
            solves,
            unsaid,
            condition,
        })
    }
}

#[cfg(test)]
#[path = "pr_tests.rs"]
mod tests;
