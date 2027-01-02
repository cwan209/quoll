//! What Quoll keeps an eye on (`lookout.*`), as the sidebar, the cards and the page read it.

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Blind {
    pub since: String,
    /// `sign_in`, `not_reached` or `not_read`.
    pub why: String,
    pub detail: String,
    pub ask_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Lookout {
    pub id: String,
    pub name: String,
    pub url: String,
    /// Read instead of the page; `url` may then be empty.
    pub script: Option<String>,
    /// A job outside Quoll hands in what goes on.
    pub reported: bool,
    pub interval_sec: u32,
    pub call_when: String,
    /// What an agent does for each new thing; then there is no card.
    pub then: Option<String>,
    pub on: bool,
    pub blind: Option<Blind>,
    pub last_looked_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Link {
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Point {
    pub at: String,
    pub value: f64,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Mark {
    pub at: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Chart {
    pub label: String,
    pub unit: String,
    pub points: Vec<Point>,
    pub mark: Option<Mark>,
}

/// What one click hands to Quoll.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Job {
    pub label: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Triage {
    pub headline: String,
    pub cause: Option<String>,
    pub evidence: Option<String>,
    pub suggest: Option<String>,
    pub unsure: Option<String>,
    pub links: Vec<Link>,
    pub chart: Option<Chart>,
    pub job: Option<Job>,
}

/// One thing on the page, such as one incident.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Sighting {
    pub id: String,
    pub key: String,
    pub title: String,
    pub url: Option<String>,
    pub seen_at: String,
    /// `waiting`, `quiet` or `called`.
    pub state: String,
    pub why: String,
    pub over_at: Option<String>,
    pub triage: Option<Triage>,
    pub ask_id: Option<String>,
    /// The task that was started for it.
    pub task_id: Option<String>,
    /// It was there when the lookout was turned on: `state` is what it would have done.
    pub earlier: bool,
    /// `call` or `quiet`.
    pub taught: Option<String>,
    pub updated_at: String,
}

impl Sighting {
    /// What is wrong, in one line.
    #[must_use]
    pub fn headline(&self) -> &str {
        self.triage.as_ref().map_or(&self.title, |t| &t.headline)
    }
}

/// A lookout with what the person is being called for.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Watched {
    pub lookout: Lookout,
    pub calling: Vec<Sighting>,
}

/// What an open card of a lookout is about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum About<'a> {
    Call(&'a Lookout, &'a Sighting),
    Blind(&'a Lookout, &'a Blind),
}

impl super::Data {
    #[must_use]
    pub fn lookout(&self, id: &str) -> Option<&Watched> {
        self.lookouts.iter().find(|w| w.lookout.id == id)
    }

    /// The lookout whose card ask `id` is, and what it says.
    #[must_use]
    pub fn lookout_of(&self, id: &str) -> Option<About<'_>> {
        self.lookouts.iter().find_map(|w| {
            let l = &w.lookout;
            let blind = (l.blind.as_ref()).filter(|b| b.ask_id.as_deref() == Some(id));
            let call = || w.calling.iter().find(|s| s.ask_id.as_deref() == Some(id));
            blind
                .map(|b| About::Blind(l, b))
                .or_else(|| call().map(|s| About::Call(l, s)))
        })
    }
}
