//! A stretch of old chat the person jumped to (Luke 12/31: "能翻以前的聊天"). The chat keeps its
//! newest pages; this stands in front of them, read on in both directions, until it reaches them.

use std::rc::Rc;

use serde_json::Value;

use super::chat::Line;
use super::days;
use super::pages::Pages;

/// Bytes of a message that takes a few lines at most.
const SHORT: usize = 300;

/// Where a jump goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Goal {
    /// The first message of a day; `id` is one of its first.
    Day {
        day: jiff::civil::Date,
        id: String,
    },
    Message {
        id: String,
    },
}

impl Goal {
    #[must_use]
    pub fn id(&self) -> &str {
        match self {
            Self::Day { id, .. } | Self::Message { id } => id,
        }
    }

    /// Its place among `lines`. A message that does not show has the next one's.
    #[must_use]
    pub fn place<'a>(&self, mut lines: impl Iterator<Item = &'a Line> + Clone) -> Option<usize> {
        let of_day = match self {
            Self::Day { day, .. } => lines
                .clone()
                .position(|l| l.at.and_then(days::of) == Some(*day)),
            Self::Message { .. } => None,
        };
        of_day.or_else(|| lines.position(|l| l.id.as_str() >= self.id()))
    }

    /// The message to put at the top of the view: with one found, also what it answers, unless
    /// that is long enough to push it out.
    #[must_use]
    pub fn top<'a>(&self, mut lines: impl Iterator<Item = &'a Line> + Clone) -> Option<usize> {
        let i = self.place(lines.clone())?;
        let before = i
            .checked_sub(1)
            .filter(|_| matches!(self, Self::Message { .. }));
        let short = |l: &Line| l.text.len() < SHORT && !l.text.contains("](");
        let before = before.filter(|b| lines.nth(*b).is_some_and(short));
        Some(before.unwrap_or(i))
    }
}

#[derive(Debug)]
pub struct Visit {
    pages: Pages,
    /// The last row read, while there are rows after it.
    newer: Option<String>,
}

fn rows(page: &Value) -> &[Value] {
    page["items"].as_array().map_or(&[], Vec::as_slice)
}

/// `captain.since`'s last row, if there are more.
fn end(page: &Value) -> Option<String> {
    let more = page["more"] == true;
    let last = rows(page).last().filter(|_| more)?;
    last["id"].as_str().map(str::to_owned)
}

impl Visit {
    /// From the page before a message (`captain.history`) and the one from it on (`captain.since`).
    #[must_use]
    pub fn new(before: &Value, since: &Value) -> Self {
        Self {
            pages: Pages::holding(
                &[rows(before), rows(since)].concat(),
                before["nextCursor"].as_str().map(str::to_owned),
            ),
            newer: end(since),
        }
    }

    #[must_use]
    pub fn pages(&self) -> &Pages {
        &self.pages
    }

    pub fn pages_mut(&mut self) -> &mut Pages {
        &mut self.pages
    }

    /// Where to read on towards the newest message.
    #[must_use]
    pub fn newer_at(&self) -> Option<&str> {
        self.newer.as_deref()
    }

    /// The page from row `at` on, unless the person went elsewhere since it was asked for.
    pub fn newer(&mut self, at: &str, page: &Value) {
        if self.newer_at() != Some(at) {
            return;
        }
        // One that brings nothing would be asked for again and again.
        self.newer = end(page).filter(|to| to != at);
        let known = self.pages.joined();
        let new = rows(page).iter().filter(|r| r["id"] != at);
        let items: Vec<Value> = rows(&known).iter().chain(new).cloned().collect();
        self.pages = Pages::holding(&items, self.pages.cursor());
    }

    /// The whole chat from here to the newest message, once this has reached the `live` pages.
    #[must_use]
    pub fn joined_with(&self, live: &Pages) -> Option<Pages> {
        let (mine, live): (Rc<Value>, Rc<Value>) = (self.pages.joined(), live.joined());
        let first = &rows(&live).first()?["id"];
        let at = rows(&mine).iter().position(|r| r["id"] == *first)?;
        let items = [&rows(&mine)[..at], rows(&live)].concat();
        Some(Pages::holding(&items, self.pages.cursor()))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// In seconds.
    const DAY: i64 = 86_400;

    fn items(ids: std::ops::Range<usize>) -> Vec<Value> {
        ids.map(|n| json!({"id": format!("m_{n:03}")})).collect()
    }

    fn since(ids: std::ops::Range<usize>, more: bool) -> Value {
        json!({"items": items(ids), "more": more})
    }

    fn ids(p: &Pages) -> Vec<usize> {
        let number = |r: &Value| r["id"].as_str().unwrap()[2..].parse().unwrap();
        rows(&p.joined()).iter().map(number).collect()
    }

    #[test]
    fn a_visit_reads_on_until_it_reaches_the_newest_pages() {
        let live = Pages::holding(&items(100..120), Some("m_100".into()));
        let before = json!({"items": items(30..40), "nextCursor": "m_030"});
        let mut v = Visit::new(&before, &since(40..60, true));
        assert_eq!(ids(v.pages()), (30..60).collect::<Vec<_>>());
        assert_eq!(v.newer_at(), Some("m_059"));
        assert!(v.joined_with(&live).is_none());

        // It begins with the row it was asked from.
        v.newer("m_059", &since(59..90, true));
        // An answer to a read from before is not put behind again.
        v.newer("m_059", &since(59..90, true));
        assert_eq!(ids(v.pages()), (30..90).collect::<Vec<_>>());
        v.newer("m_089", &since(89..110, true));
        let whole = v.joined_with(&live).expect("they touch");
        assert_eq!(ids(&whole), (30..120).collect::<Vec<_>>());
        assert_eq!(whole.cursor().as_deref(), Some("m_030"));
    }

    #[test]
    fn a_goal_is_found_by_its_day_or_its_message() {
        let line = |id: &str, at: i64| Line {
            id: id.into(),
            who: super::super::chat::Who::You,
            text: "x".into(),
            at: Some(at),
            sent: super::super::chat::Sent::Plain,
            turn: String::new(),
        };
        let lines = [
            line("m_1", 20_000 * DAY),
            line("m_3", 20_002 * DAY),
            line("m_4", 20_002 * DAY + 1),
        ];
        let day = days::of(20_002 * DAY).unwrap();
        let of = |goal: Goal| goal.place(lines.iter());
        assert_eq!(
            of(Goal::Day {
                day,
                id: "m_4".into()
            }),
            Some(1)
        );
        assert_eq!(of(Goal::Message { id: "m_4".into() }), Some(2));
        let top = |id: &str| Goal::Message { id: id.into() }.top(lines.iter());
        assert_eq!((top("m_4"), top("m_1")), (Some(1), Some(0)));
        // A row that shows nothing, such as a tool call.
        assert_eq!(of(Goal::Message { id: "m_2".into() }), Some(1));
        assert_eq!(of(Goal::Message { id: "m_9".into() }), None);
    }
}
