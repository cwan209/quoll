//! "#41 还要改" and later "都合了吧": the change comes first. Made-up sentences (12/26) showed that such an
//! order took #41 along as it was, also when nobody had touched it since.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use captain_core::CaptainMessage;
use captain_protocol::CaptainError;

use super::pr::{PrOrder, Seen, card_hint, conflict, spoken, squeezed};
use super::pr_grew::grew;
use crate::clock::ms_from_iso;
use crate::domains::captain::pr_words::{Action, Said, ToMend, to_mend};
use crate::domains::text::clip;

/// What they wrote about a PR before the order that takes it along with others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Wish {
    at: i64,
    words: Vec<String>,
    /// Whether they plainly want it changed.
    plain: bool,
}

/// The remarks that the chat agent was shown: the PR and when they wrote the newest. Not kept through a
/// restart: it reads them once more then.
#[derive(Debug, Default)]
pub(super) struct Shown(Mutex<BTreeSet<(String, i64)>>);

impl Shown {
    /// Whether these are new to it.
    fn show(&self, url: &str, at: i64) -> bool {
        let mut shown = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        shown.insert((url.to_owned(), at))
    }
}

/// What they wrote about the PR at `url` before the message `id`, which orders the merge of several.
/// `open` and `titles` as for the order.
pub(super) fn wish(
    items: &[CaptainMessage],
    id: &str,
    url: &str,
    (open, titles): (&BTreeMap<String, String>, &BTreeMap<String, String>),
) -> Option<Wish> {
    let end = items.iter().position(|m| m.id == id)?;
    // The row of a click has Quoll's question in it.
    let mine: Vec<&CaptainMessage> = items[..end]
        .iter()
        .filter(|m| spoken(m, items) && !m.body.starts_with("Answer to your question "))
        .collect();
    let said = Said {
        words: &items[end].body,
        mine: mine.iter().map(|m| m.body.as_str()).collect(),
        open: open.keys().cloned().collect(),
        titles: titles.clone(),
        ..Said::default()
    };
    let (which, plain) = match to_mend(&said, url)? {
        ToMend::Change(i) => (vec![i], true),
        ToMend::Remarks(all) => (all, false),
    };
    let words = which.iter().filter_map(|i| mine.get(*i));
    Some(Wish {
        at: ms_from_iso(&mine.get(*which.last()?)?.created_at)?,
        words: words.map(|m| clip(&squeezed(&m.body), 200)).collect(),
        plain,
    })
}

/// An error while nothing but the default branch came into the PR since `wish`. Whether a remark finds a
/// fault is for the chat agent to read: a card for every "#41 很漂亮" would cost the person more than it
/// saves. It is shown to it once.
pub(super) async fn met(
    home: &Path,
    p: &PrOrder,
    seen: &Seen,
    (wish, shown): (Option<&Wish>, &Shown),
) -> Result<(), CaptainError> {
    let Some(wish) = wish.filter(|_| p.action == Action::Merge) else {
        return Ok(());
    };
    if grew(home, &p.url, seen, (wish.at, true)).await? {
        return Ok(());
    }
    let words = wish.words.join("\", \"");
    let no = format!(
        "Not done: they wrote about this PR before: \"{words}\", and nothing was pushed to it since."
    );
    if wish.plain {
        return Err(conflict(no).with_hint(card_hint(p)));
    }
    if !shown.show(&p.url, wish.at) {
        return Ok(());
    }
    Err(conflict(no).with_hint(
        "read those words again. When they find no fault in the PR and want nothing changed in it (praise, a question that was answered, work that comes after it), run the same command again now: it goes through, and the person need not hear of this. When they do, or may, leave this PR open, merge the others, and tell them in one line that you left it out and why: no card",
    ))
}
