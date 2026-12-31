//! "要我在 #834 下面留这句话吗？", "留吧" cost a card, though the words stood right above (real Claude, 12/31). A
//! small model reads such an answer, as it does for an order to close (`pr_close_look.rs`). The daemon
//! itself looks that Quoll's last message, or the one card that waits, shows the comment, all of it, and names the PR, and that the
//! person wrote nothing else since and no word against it: what is posted is read by others.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use captain_core::{Ask, CaptainMessage};
use captain_protocol::CaptainError;
use regex::Regex;

use super::Captain;
use super::pr::{FRESH_MS, Given, PrOrder, is_used, spoken, squeezed};
use super::pr_agreed::shown_before;
use super::pr_green::since;
use super::pr_second_look::{bare, has_twin, name_of};
use super::push_second_look::{Going, Rules};
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{about, is_held_up, speaks_of, urls};

static COMMENT: Rules = Rules {
    system: "You check whether a person told an assistant to post a comment. You answer with JSON only.",
    text: include_str!("pr_comment_look.md"),
};

static QUOTED: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r#"“([^”]+)”|「([^」]+)」|『([^』]+)』|"([^"\n]+)"|`([^`\n]+)`"#).ok()
});

/// Whether `message` shows `text` as a passage of its own: a part of one is not what they agreed to.
fn shows(message: &str, text: &str) -> bool {
    let is_it = |s: &str| !text.is_empty() && squeezed(s) == squeezed(text);
    let (mut quote, mut fenced) = (String::new(), None::<String>);
    for line in message.lines().chain([""]) {
        if line.trim_start().starts_with("```") {
            fenced = match fenced.take() {
                Some(block) if is_it(&block) => return true,
                Some(_) => None,
                None => Some(String::new()),
            };
        } else if let Some(block) = &mut fenced {
            block.push_str(line);
            block.push('\n');
        } else if let Some(q) = line.trim_start().strip_prefix('>') {
            quote.push_str(q);
            quote.push('\n');
        } else if is_it(&std::mem::take(&mut quote)) {
            return true;
        }
    }
    let mut marked = (QUOTED.iter()).flat_map(|r| r.captures_iter(message));
    marked.any(|c| c.iter().skip(1).flatten().any(|m| is_it(m.as_str())))
}

/// Whether the only card that waits is Quoll's, came after the person's message before `said`, and shows
/// `text` for the PR at `url`: "嗯 就这么跟他说" to one cost a click all the same (real Claude, 12/31).
fn on_the_card(
    items: &[CaptainMessage],
    open: &[Ask],
    said: &CaptainMessage,
    url: &str,
    text: &str,
) -> bool {
    let before = (items.iter()).rfind(|m| spoken(m, items) && m.created_at < said.created_at);
    let [card] = open else {
        return false;
    };
    card.author == "captain"
        && card.created_at < said.created_at
        && before.is_none_or(|b| b.created_at < card.created_at)
        && about(&card.body, url, text).is_some()
}

/// The person's newest message, when it has the words of `p` and answers a message or a card of Quoll that
/// shows the comment and names the PR.
fn answering<'a>(
    items: &'a [CaptainMessage],
    open: &[Ask],
    p: &PrOrder,
) -> Option<&'a CaptainMessage> {
    let text = p.text.as_deref()?;
    let said = items.iter().rfind(|m| spoken(m, items))?;
    let known: BTreeSet<String> = items.iter().flat_map(|m| urls(&m.body)).collect();
    let others: Vec<&str> = known.iter().map(String::as_str).collect();
    let words = bare(&p.words);
    let theirs = !words.is_empty()
        && bare(&said.body).contains(&words)
        && !said.body.starts_with("Answer to your question ")
        && !said.body.contains(['?', '？'])
        && !is_held_up(&said.body);
    let in_the_chat = |asked: &CaptainMessage| {
        // The comment may name a PR as well, and is none of Quoll's words about where it goes.
        let around = squeezed(&asked.body).replace(&squeezed(text), " ");
        known.contains(&p.url)
            && speaks_of(&around, &p.url, &known)
            && !has_twin(&around, &p.url, &others)
            && shows(&asked.body, text)
    };
    let shown = || {
        shown_before(items, said, &p.url).is_some_and(in_the_chat)
            || on_the_card(items, open, said, &p.url, text)
    };
    (theirs && shown()).then_some(said)
}

impl Captain {
    /// The yes to the comment of `p` in words that no pattern knows.
    pub(super) async fn told_to_comment(&self, p: &PrOrder) -> Result<Option<Given>, CaptainError> {
        let (items, _) = self.store.query(since)?;
        let Some(m) = answering(&items, &self.open_cards()?, p) else {
            return Ok(None);
        };
        let at = ms_from_iso(&m.created_at).unwrap_or_default();
        if self.rt.clock.now_ms() - at > FRESH_MS || is_used(&items, p, &m.id) {
            return Ok(None);
        }
        let text = p.text.as_deref().unwrap_or_default();
        let going = Going {
            rules: &COMMENT,
            what: format!("comment on {}: {text}", name_of(&p.url)),
            others: Vec::new(),
        };
        let quote = self.close_read.order(&self.rt, &self.store, &going).await;
        // Anew: they may have written while the model read.
        let (items, _) = self.store.query(since)?;
        let still = answering(&items, &self.open_cards()?, p).is_some_and(|o| o.id == m.id);
        let theirs = still
            && quote.is_some_and(|q| !bare(&q).is_empty() && bare(&m.body).contains(&bare(&q)));
        Ok(theirs.then(|| Given::plain(m.id.clone(), at)))
    }
}

#[cfg(test)]
mod tests {
    use captain_core::{CaptainMessageKind, Origin};

    use super::*;
    use crate::domains::captain::pr_words::Action;

    const URL: &str = "https://github.com/acme/school/pull/834";
    const TEXT: &str = "@nilsholm Could you take a look at this?";
    const ASKED: &str = "**我发不了消息给 Nils**。[#834](https://github.com/acme/school/pull/834) 已经可以看了，你把这段发过去就行：\n\n```text\nHi Nils, could you take a look at this PR?\n```\n\n或者我在 PR 下面留言，内容是 “@nilsholm Could you take a look at this?”，GitHub 会通知对方。\n\n要我在夜校 #834 下面留这句话吗？";

    fn row(i: usize, body: &str, theirs: bool) -> CaptainMessage {
        let (kind, origin) = if theirs {
            (CaptainMessageKind::UserText, Origin::User)
        } else {
            (CaptainMessageKind::AssistantText, Origin::CaptainSay)
        };
        CaptainMessage {
            id: format!("m_{i}"),
            run_id: "r_1".into(),
            turn_id: format!("t_{i}"),
            kind,
            body: body.to_owned(),
            origin,
            ok: None,
            created_at: format!("2026-12-31T09:0{i}:00.000Z"),
        }
    }

    fn found(asked: &str, said: &str, text: &str) -> bool {
        let rows = [row(1, asked, false), row(2, said, true)];
        let p = PrOrder {
            url: URL.into(),
            action: Action::Comment,
            words: said.into(),
            text: Some(text.into()),
        };
        answering(&rows, &[], &p).is_some()
    }

    #[test]
    fn an_answer_to_the_comment_shown_is_read() {
        assert!(found(ASKED, "留吧", TEXT));
        for no in ["先别留", "留在那儿干嘛？", "不用", "等 Nils 回来"] {
            assert!(!found(ASKED, no, TEXT), "{no}");
        }
        assert!(!found(ASKED, "留吧", "Could you take a look"), "a part");
        assert!(!found(ASKED, "留吧", "@nilsholm Please merge this."));
        let other = ASKED.replace("834", "833");
        assert!(!found(&other, "留吧", TEXT), "another PR");
        let twin = format!("{ASKED} https://github.com/acme/shop/pull/834");
        let twin = twin.replace("https://github.com/acme/school/pull/834", "834");
        assert!(!found(&twin, "留吧", TEXT), "of another repository");
    }

    #[test]
    fn what_came_between_is_answered_first() {
        let p = PrOrder {
            url: URL.into(),
            action: Action::Comment,
            words: "留吧".into(),
            text: Some(TEXT.into()),
        };
        let mut rows = vec![row(1, ASKED, false), row(3, "留吧", true)];
        assert!(answering(&rows, &[], &p).is_some());
        rows.insert(1, row(2, "要删掉旧的那张图吗？", false));
        assert!(answering(&rows, &[], &p).is_none());
        rows.remove(1);
        rows.push(row(4, "首页改一下", true));
        assert!(
            answering(&rows, &[], &p).is_none(),
            "not their newest words"
        );
    }

    #[test]
    fn an_answer_to_the_only_card_is_read() {
        let card = |author: &str, minute: u32, url: &str| -> Ask {
            serde_json::from_value(serde_json::json!({
                "id": "a_1", "author": author, "kind": "question", "routeTo": "user", "state": "open",
                "body": format!("在 {url} 下面留言：{TEXT} 可以吗？ 这个 PR 写折叠桌由谁收。"),
                "options": ["留言", "不留"], "createdAt": format!("2026-12-31T09:0{minute}:30.000Z"),
            }))
            .unwrap()
        };
        let found = |open: &[Ask], said: &str| {
            let rows = [
                row(1, "跟 Nils 说一声 834 可以看了", true),
                row(3, "留言写好了，在「等你处理」里，你点一下我就发。", false),
                row(4, said, true),
            ];
            let p = PrOrder {
                url: URL.into(),
                action: Action::Comment,
                words: said.into(),
                text: Some(TEXT.into()),
            };
            answering(&rows, open, &p).is_some()
        };
        let (own, yes) = (card("captain", 2, URL), "嗯 就这么跟他说");
        assert!(found(std::slice::from_ref(&own), yes));
        assert!(!found(std::slice::from_ref(&own), "先别说"));
        assert!(!found(&[], yes));
        assert!(!found(&[own.clone(), own], yes), "which one?");
        assert!(!found(&[card("run:r_1", 2, URL)], yes));
        assert!(!found(&[card("captain", 0, URL)], yes), "an older one");
        assert!(!found(&[card("captain", 5, URL)], yes), "a later one");
        let other = URL.replace("834", "833");
        assert!(!found(&[card("captain", 2, &other)], yes));
    }

    #[test]
    fn a_comment_is_shown_when_it_stands_alone() {
        for m in [
            "> Yes, it\n> stays.\n\n发吗？",
            "```\nYes, it stays.\n```",
            "写「Yes, it stays.」",
            "> Yes, it stays.",
        ] {
            assert!(shows(m, "Yes, it stays."), "{m}");
        }
        for m in ["> Yes, it stays. Not now.", "Yes, it stays.", "“Yes”"] {
            assert!(!shows(m, "Yes, it stays."), "{m}");
        }
    }
}
