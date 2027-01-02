//! Pages watched for the person, without an end (protocol 1.118). What was asked for and what was
//! seen are events; what the last look read is not ([`PageSeen`]).

use captain_protocol::IdKind;
use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::error::{OrInternal, internal};
use crate::sql::{Obj, execute, object, query, query_one, resolve_id, to_obj};
use crate::tx::{Ctx, Tx};
use crate::{CommandOutput, Core, Result};

/// How often a lookout looks when nobody said.
const INTERVAL_SEC: u32 = 300;
/// What `lookout.get` returns without a limit.
const SHOWN: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlindWhy {
    SignIn,
    NotReached,
    NotRead,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Blind {
    pub since: String,
    pub why: BlindWhy,
    pub detail: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask_id: Option<String>,
}

/// A lookout (wire `Lookout`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lookout {
    pub id: String,
    pub name: String,
    pub asked: String,
    pub url: String,
    /// Read instead of the page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// A job outside hands in what there is to read ([`Report`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reported: bool,
    pub call_when: String,
    /// What an agent does for each new thing, in place of a card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
    pub interval_sec: u32,
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blind: Option<Blind>,
    /// Never in the stored row or an event: [`PageSeen`] has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_looked_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SightingState {
    Waiting,
    Quiet,
    Called,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Taught {
    Call,
    Quiet,
}

/// What a lookout says about one thing on its page (wire `Sighting` without what the store adds).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seen {
    pub key: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub state: SightingState,
    pub why: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub judge_again_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over_at: Option<String>,
    /// As the snapshot has it; the daemon checks it before it gets here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub triage: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ask_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub earlier: bool,
}

/// One thing seen (wire `Sighting`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sighting {
    pub id: String,
    pub lookout_id: String,
    #[serde(flatten)]
    pub seen: Seen,
    pub seen_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taught: Option<Taught>,
    pub updated_at: String,
}

/// What the last look read. Its content is the daemon's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PageSeen {
    /// The last look that saw the page.
    #[serde(skip)]
    pub looked_at: Option<String>,
    pub lines: Vec<String>,
    /// Lines that change all the time and never meant anything, without their digits.
    pub noise: Vec<String>,
    /// When a model last said what the page means.
    pub judged_at: Option<String>,
    /// Looks in a row that saw nothing, and since when.
    pub misses: u32,
    pub missing_since: Option<String>,
}

/// What a job outside handed in last: what goes on, or why it could not find out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    #[serde(skip)]
    pub at: String,
    pub said: std::result::Result<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportParams {
    pub id: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub failed: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddParams {
    pub name: String,
    pub asked: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub script: Option<String>,
    #[serde(default)]
    pub reported: bool,
    pub call_when: String,
    #[serde(default)]
    pub then: Option<String>,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub interval_sec: Option<u32>,
    /// It waits for the person to turn it on. Only the daemon says so.
    #[serde(skip)]
    pub off: bool,
}

/// Where a lookout has what it reads from, as its file says it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Source {
    pub url: String,
    pub script: Option<String>,
    pub reported: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetParams {
    pub id: String,
    #[serde(default)]
    pub on: Option<bool>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub script: Option<String>,
    /// All of it at once. Only the daemon says so.
    #[serde(skip_deserializing)]
    pub source: Option<Source>,
    #[serde(default)]
    pub call_when: Option<String>,
    #[serde(default)]
    pub then: Option<String>,
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub interval_sec: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookoutRef {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetParams {
    pub id: String,
    #[serde(default)]
    pub limit: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeachParams {
    pub sighting: String,
    #[serde(rename = "as")]
    pub taught: Taught,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct One {
    pub lookout: Lookout,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WithSightings {
    pub lookout: Lookout,
    pub sightings: Vec<Sighting>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    pub lookout: Lookout,
    /// Called, and its card is still open.
    pub calling: Vec<Sighting>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Lookouts {
    pub items: Vec<Listed>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OneSighting {
    pub sighting: Sighting,
}

fn rows<T: DeserializeOwned>(
    conn: &Connection,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
) -> Result<Vec<T>> {
    query(conn, sql, params, |r| {
        let body: String = r.get(0).or_internal()?;
        serde_json::from_str(&body).or_internal()
    })
}

fn put_lookout(conn: &Connection, l: &Lookout) -> Result<()> {
    let body = serde_json::to_string(l).or_internal()?;
    execute(
        conn,
        "INSERT INTO lookouts (id, body) VALUES (?1, ?2)
         ON CONFLICT(id) DO UPDATE SET body = excluded.body",
        &[&l.id, &body],
    )
    .map(drop)
}

fn put_sighting(conn: &Connection, s: &Sighting) -> Result<()> {
    let body = serde_json::to_string(s).or_internal()?;
    execute(
        conn,
        "INSERT INTO sightings (id, lookout_id, seen_at, ask_id, body) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(id) DO UPDATE SET ask_id = excluded.ask_id, body = excluded.body",
        &[&s.id, &s.lookout_id, &s.seen_at, &s.seen.ask_id, &body],
    )
    .map(drop)
}

fn load(conn: &Connection, id: &str) -> Result<Lookout> {
    let id = resolve_id(conn, IdKind::Lookout, id)?;
    rows(conn, "SELECT body FROM lookouts WHERE id = ?1", &[&id])?
        .pop()
        .ok_or_else(|| internal("lookout row vanished"))
}

fn load_sighting(conn: &Connection, id: &str) -> Result<Sighting> {
    let id = resolve_id(conn, IdKind::Sighting, id)?;
    rows(conn, "SELECT body FROM sightings WHERE id = ?1", &[&id])?
        .pop()
        .ok_or_else(|| internal("sighting row vanished"))
}

fn page(conn: &Connection, id: &str) -> Result<PageSeen> {
    let found = query_one(
        conn,
        "SELECT body, looked_at FROM lookout_pages WHERE lookout_id = ?1",
        &[&id],
        |r| {
            let body: String = r.get(0).or_internal()?;
            let mut page: PageSeen = serde_json::from_str(&body).or_internal()?;
            page.looked_at = r.get(1).or_internal()?;
            Ok(page)
        },
    )?;
    Ok(found.unwrap_or_default())
}

/// As clients get it.
fn shown(conn: &Connection, mut l: Lookout) -> Result<Lookout> {
    l.last_looked_at = page(conn, &l.id)?.looked_at;
    Ok(l)
}

fn write(tx: &mut Tx<'_>, event: &str, l: &Lookout) -> Result<()> {
    put_lookout(tx.conn, l)?;
    let payload = object(json!({ "lookout": to_obj(l)? }));
    tx.emit(event, "lookout", &l.id, payload).map(drop)
}

fn write_sighting(tx: &mut Tx<'_>, s: &Sighting) -> Result<()> {
    put_sighting(tx.conn, s)?;
    let payload = object(json!({ "sighting": to_obj(s)? }));
    tx.emit("lookout.sighted", "lookout", &s.lookout_id, payload)
        .map(drop)
}

/// Rebuild from one `lookout.*` event.
pub(crate) fn replay(conn: &Connection, kind: &str, id: &str, p: &Obj) -> Result<()> {
    let row = |name: &str| {
        p.get(name)
            .cloned()
            .ok_or_else(|| internal(format!("event payload has no {name}")))
    };
    match kind {
        "lookout.added" | "lookout.updated" => put_lookout(
            conn,
            &serde_json::from_value(row("lookout")?).or_internal()?,
        ),
        "lookout.sighted" => put_sighting(
            conn,
            &serde_json::from_value(row("sighting")?).or_internal()?,
        ),
        "lookout.removed" => {
            execute(conn, "DELETE FROM sightings WHERE lookout_id = ?1", &[&id])?;
            execute(conn, "DELETE FROM lookouts WHERE id = ?1", &[&id]).map(drop)
        }
        other => Err(internal(format!("no replay for {other}"))),
    }
}

impl Core {
    pub fn lookout_add(&mut self, ctx: &Ctx, p: &AddParams) -> Result<CommandOutput<One>> {
        self.command("lookout.add", ctx, p, |tx| {
            let lookout = Lookout {
                id: tx.new_id(IdKind::Lookout)?,
                name: p.name.trim().to_owned(),
                asked: p.asked.trim().to_owned(),
                url: p.url.clone(),
                script: p.script.clone(),
                reported: p.reported && p.script.is_none(),
                call_when: p.call_when.trim().to_owned(),
                then: p.then.as_ref().map(|t| t.trim().to_owned()),
                repo: p.repo.clone(),
                interval_sec: p.interval_sec.unwrap_or(INTERVAL_SEC),
                on: !p.off,
                blind: None,
                last_looked_at: None,
                created_at: tx.now().to_owned(),
                updated_at: tx.now().to_owned(),
            };
            write(tx, "lookout.added", &lookout)?;
            Ok(One { lookout })
        })
    }

    pub fn lookout_list(&self) -> Result<Lookouts> {
        let all: Vec<Lookout> = rows(&self.conn, "SELECT body FROM lookouts ORDER BY id", &[])?;
        let items = all
            .into_iter()
            .map(|l| {
                let calling = rows(
                    &self.conn,
                    "SELECT s.body FROM sightings s JOIN asks a ON a.id = s.ask_id
                     WHERE s.lookout_id = ?1 AND a.state = 'open' ORDER BY s.seen_at DESC, s.id DESC",
                    &[&l.id],
                )?;
                Ok(Listed {
                    lookout: shown(&self.conn, l)?,
                    calling,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Lookouts { items })
    }

    pub fn lookout_get(&self, p: &GetParams) -> Result<WithSightings> {
        let l = load(&self.conn, &p.id)?;
        let sightings = rows(
            &self.conn,
            "SELECT body FROM sightings WHERE lookout_id = ?1
             ORDER BY seen_at DESC, id DESC LIMIT ?2",
            &[&l.id, &p.limit.unwrap_or(SHOWN)],
        )?;
        Ok(WithSightings {
            lookout: shown(&self.conn, l)?,
            sightings,
        })
    }

    pub fn lookout_set(&mut self, ctx: &Ctx, p: &SetParams) -> Result<CommandOutput<One>> {
        self.command("lookout.set", ctx, p, |tx| {
            let before = load(tx.conn, &p.id)?;
            let mut l = before.clone();
            let words = [(&p.name, &mut l.name), (&p.call_when, &mut l.call_when)];
            for (new, field) in words {
                if let Some(new) = new {
                    new.trim().clone_into(field);
                }
            }
            if let Some(url) = &p.url {
                url.clone_into(&mut l.url);
            }
            if p.script.is_some() {
                l.script.clone_from(&p.script);
                l.reported = false;
            }
            if let Some(s) = &p.source {
                l.url.clone_from(&s.url);
                l.script.clone_from(&s.script);
                l.reported = s.reported;
            }
            let moved =
                l.url != before.url || l.script != before.script || l.reported != before.reported;
            if let Some(then) = &p.then {
                l.then = Some(then.trim().to_owned());
            }
            if p.repo.is_some() {
                l.repo.clone_from(&p.repo);
            }
            l.interval_sec = p.interval_sec.unwrap_or(l.interval_sec);
            l.on = p.on.unwrap_or(l.on);
            // A first `then` changes who says what is new; other words for it do not.
            let took_over = l.then.is_some() != before.then.is_some();
            if moved || took_over || l.call_when != before.call_when || l.on != before.on {
                // All that is on the page is judged anew: nobody looked while it was off, and the
                // old answers went by another page or another rule.
                execute(
                    tx.conn,
                    "DELETE FROM lookout_pages WHERE lookout_id = ?1",
                    &[&l.id],
                )?;
            }
            if moved || !l.on {
                l.blind = None;
            }
            if l != before {
                tx.now().clone_into(&mut l.updated_at);
                write(tx, "lookout.updated", &l)?;
            }
            Ok(One {
                lookout: shown(tx.conn, l)?,
            })
        })
    }

    /// Since when and why it sees nothing, or that it sees again.
    pub fn lookout_blind(
        &mut self,
        ctx: &Ctx,
        id: &str,
        blind: Option<&Blind>,
    ) -> Result<CommandOutput<One>> {
        self.command("lookout.blind", ctx, &(id, blind), |tx| {
            let mut l = load(tx.conn, id)?;
            if l.blind.as_ref() != blind {
                l.blind = blind.cloned();
                tx.now().clone_into(&mut l.updated_at);
                write(tx, "lookout.updated", &l)?;
            }
            Ok(One { lookout: l })
        })
    }

    /// Write down what a look saw: the same key is the same thing.
    pub fn lookout_saw(
        &mut self,
        ctx: &Ctx,
        id: &str,
        seen: &[Seen],
    ) -> Result<CommandOutput<Vec<Sighting>>> {
        self.command("lookout.saw", ctx, &(id, seen), |tx| {
            let l = load(tx.conn, id)?;
            let known: Vec<Sighting> = rows(
                tx.conn,
                "SELECT body FROM sightings WHERE lookout_id = ?1 ORDER BY seen_at, id",
                &[&l.id],
            )?;
            let mut out = Vec::new();
            for s in seen {
                // The same thing again after it was over is another one, with a card of its own.
                let old = (known.iter().rev().find(|k| k.seen.key == s.key))
                    .filter(|k| k.seen.over_at.is_none() || s.over_at.is_some());
                if let Some(old) = old.filter(|o| o.seen == *s) {
                    out.push(old.clone());
                    continue;
                }
                let sighting = Sighting {
                    id: match old {
                        Some(o) => o.id.clone(),
                        None => tx.new_id(IdKind::Sighting)?,
                    },
                    lookout_id: l.id.clone(),
                    seen: s.clone(),
                    seen_at: old.map_or_else(|| tx.now().to_owned(), |o| o.seen_at.clone()),
                    taught: old.and_then(|o| o.taught),
                    updated_at: tx.now().to_owned(),
                };
                write_sighting(tx, &sighting)?;
                out.push(sighting);
            }
            Ok(out)
        })
    }

    pub fn lookout_teach(
        &mut self,
        ctx: &Ctx,
        p: &TeachParams,
    ) -> Result<CommandOutput<OneSighting>> {
        self.command("lookout.teach", ctx, p, |tx| {
            let mut sighting = load_sighting(tx.conn, &p.sighting)?;
            if sighting.taught != Some(p.taught) {
                sighting.taught = Some(p.taught);
                tx.now().clone_into(&mut sighting.updated_at);
                write_sighting(tx, &sighting)?;
            }
            Ok(OneSighting { sighting })
        })
    }

    /// Nothing of it stays, in the log neither: a page behind a sign-in was read for the person, and
    /// they delete it for good.
    pub fn lookout_remove(
        &mut self,
        ctx: &Ctx,
        p: &LookoutRef,
    ) -> Result<CommandOutput<LookoutRef>> {
        self.command("lookout.remove", ctx, p, |tx| {
            let id = load(tx.conn, &p.id)?.id;
            for sql in [
                "DELETE FROM events WHERE entity = 'lookout' AND entity_id = ?1",
                "DELETE FROM sightings WHERE lookout_id = ?1",
                "DELETE FROM lookout_pages WHERE lookout_id = ?1",
                "DELETE FROM lookout_reports WHERE lookout_id = ?1",
                "DELETE FROM lookouts WHERE id = ?1",
            ] {
                execute(tx.conn, sql, &[&id])?;
            }
            tx.emit("lookout.removed", "lookout", &id, Obj::new())?;
            Ok(LookoutRef { id })
        })
    }

    /// Keep what a job outside handed in, in place of what it said before.
    pub fn lookout_report(
        &mut self,
        ctx: &Ctx,
        id: &str,
        said: &std::result::Result<String, String>,
    ) -> Result<CommandOutput<One>> {
        self.command("lookout.report", ctx, &(id, said), |tx| {
            let lookout = load(tx.conn, id)?;
            let report = Report {
                at: tx.now().to_owned(),
                said: said.clone(),
            };
            let body = serde_json::to_string(&report).or_internal()?;
            execute(
                tx.conn,
                "INSERT INTO lookout_reports (lookout_id, at, body) VALUES (?1, ?2, ?3)
                 ON CONFLICT(lookout_id) DO UPDATE SET at = excluded.at, body = excluded.body",
                &[&lookout.id, &report.at, &body],
            )?;
            Ok(One {
                lookout: shown(tx.conn, lookout)?,
            })
        })
    }

    pub fn lookout_last_report(&self, id: &str) -> Result<Option<Report>> {
        query_one(
            &self.conn,
            "SELECT body, at FROM lookout_reports WHERE lookout_id = ?1",
            &[&id],
            |r| {
                let body: String = r.get(0).or_internal()?;
                let mut report: Report = serde_json::from_str(&body).or_internal()?;
                report.at = r.get(1).or_internal()?;
                Ok(report)
            },
        )
    }

    pub fn lookout_page(&self, id: &str) -> Result<PageSeen> {
        page(&self.conn, id)
    }

    /// Nothing happens when the lookout was removed during the look.
    pub fn lookout_page_put(
        &mut self,
        ctx: &Ctx,
        id: &str,
        seen: &PageSeen,
    ) -> Result<CommandOutput<()>> {
        self.command("lookout.page", ctx, &(id, seen), |tx| {
            let body = serde_json::to_string(seen).or_internal()?;
            execute(
                tx.conn,
                "INSERT INTO lookout_pages (lookout_id, looked_at, body)
                 SELECT id, ?2, ?3 FROM lookouts WHERE id = ?1
                 ON CONFLICT(lookout_id) DO UPDATE SET looked_at = excluded.looked_at,
                   body = excluded.body",
                &[&id, &seen.looked_at, &body],
            )
            .map(drop)
        })
    }
}
