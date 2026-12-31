//! A Mermaid block that was read: a flowchart, a sequence diagram or a data model.

use super::erd::{self, Erd};
use super::parse::{Graph, parse};
use super::redrawn;
use super::sequence::{self, Sequence};
use crate::{t, tf};

#[allow(missing_debug_implementations)] // can be long
pub struct Drawing {
    pub(super) what: What,
    /// The parts that are not as in the diagram the person's notes were on (`redrawn`).
    pub(super) changed: Vec<String>,
}

pub(super) enum What {
    Flow(Graph),
    Sequence(Sequence),
    Erd(Erd),
}

impl Drawing {
    #[must_use]
    pub fn read(src: &str) -> Option<Self> {
        let flow = parse(src).map(What::Flow);
        let what = flow
            .or_else(|_| sequence::parse(src).map(What::Sequence))
            .or_else(|_| erd::parse(src).map(What::Erd))
            .ok()?;
        let changed = redrawn::changed(src);
        Some(Self { what, changed })
    }

    /// Which one it is, for the person and for Quoll: its kind and what it starts with.
    #[must_use]
    pub fn about(&self) -> String {
        let first = match &self.what {
            What::Flow(g) => g.nodes.first().map(|n| n.label.join(" ")),
            What::Sequence(s) => s.people.first().map(|n| n.join(" ")),
            What::Erd(e) => e.tables.first().map(|t| t.name.clone()),
        };
        tf!(
            "{}「{}」",
            "{} “{}”",
            self.kind(),
            first.unwrap_or_default()
        )
    }

    #[must_use]
    pub fn kind(&self) -> &'static str {
        match &self.what {
            What::Flow(_) => t!("流程图", "Flowchart"),
            What::Sequence(_) => t!("时序图", "Sequence diagram"),
            What::Erd(_) => t!("数据模型", "Data model"),
        }
    }

    /// Whether some of it is marked as changed.
    #[must_use]
    pub fn is_redrawn(&self) -> bool {
        !self.changed.is_empty()
    }
}
