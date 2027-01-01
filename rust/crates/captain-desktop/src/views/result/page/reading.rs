//! The reads behind the page. They take a while on a busy Mac (12 s, real Claude 1/1), so the first
//! time the agent's words are shown as soon as they are there, and a line says what is still missing.

use gpui_kit::{AnyElement, App, AsyncApp, Context, WeakEntity};
use serde_json::Value;

use super::{PAUSE, ResultTab, muted};
use crate::ui::tone::Tone;
use crate::views::problem::reason;
use crate::views::result::model::{self, Replies};
use crate::views::result::shots::Shots;
use crate::views::result::tables::Drawn;
use crate::views::result::{dropped, shots_view, tables_view};
use crate::views::task::menu::calls::Call;
use crate::views::task::shipped::{self, Item};
use crate::views::task::verdicts;
use crate::{t, tf};

/// What the last read found.
#[derive(Debug, Clone, Default)]
pub(super) struct Read {
    pub(super) replies: Replies,
    pub(super) verdicts: Value,
    /// The worker's evidence note, when no last words are left.
    pub(super) note: Option<String>,
    /// Where the work went when no PR has it, e.g. straight onto main.
    pub(super) shipped: Option<(String, Tone)>,
    /// The subtasks an agent dropped, in one line.
    pub(super) dropped: Option<String>,
    /// The task was reopened after its verdict, which is then an earlier round's.
    pub(super) old_verdict: bool,
    pub(super) tables: Option<Drawn>,
    pub(super) shots: Shots,
    pub(super) failed: Option<String>,
    /// Nothing more comes: until then the page says that it is loading.
    pub(super) whole: bool,
}

impl ResultTab {
    pub(super) fn fetch(&mut self, cx: &mut Context<Self>) {
        let result = self.call(&model::result_call(&self.task), cx);
        let (method, params) = verdicts::fetch(&self.task);
        let judged = self.call(&Call::new(method, params, ""), cx);
        let (store, task) = (self.store.clone(), self.task.clone());
        let cancelled = self.cancelled.clone();
        self.reading = Some(cx.spawn(async move |this, cx| {
            let mut read = Read::default();
            match result.await {
                Ok(v) => read.replies = model::replies(&v),
                Err(e) => {
                    let why = reason(&e);
                    read.failed =
                        Some(tf!("读不到结果：{why}", "Could not read the result: {why}"));
                }
            }
            read.verdicts = judged.await.unwrap_or_default();
            Self::so_far(&this, &read, cx);
            let Some(items) = Self::history(&this, &task, cx).await else {
                return;
            };
            let mut by_agents = Vec::new();
            for (id, title) in cancelled {
                let Some(items) = Self::history(&this, &id, cx).await else {
                    return;
                };
                by_agents.extend(dropped::by_agent(&title, &items));
            }
            read.dropped = dropped::line(&by_agents);
            if read.replies.reply.is_none() {
                read.note = model::evidence_note(&items);
            }
            read.old_verdict = shipped::verdict_is_old(&items);
            let way = shipped::read(&items);
            read.shipped = way
                .outcome
                .filter(|_| !way.outcome_old)
                .map(|(text, tone, _)| (text, tone));
            read.shots = shots_view::read(&store, &task, cx).await;
            Self::so_far(&this, &read, cx);
            read.tables = tables_view::read(&store, &task, cx).await;
            read.whole = true;
            let _ = this.update(cx, |this, cx| this.show(read, cx));
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                // Drawn again, `open` looks for news that came meanwhile.
                cx.notify();
            });
        }));
    }

    /// Shows what is there of the first read. A later one is shown whole: what it has not read yet
    /// would take away what stands there.
    fn so_far(this: &WeakEntity<Self>, read: &Read, cx: &mut AsyncApp) {
        let _ = this.update(cx, |this, cx| {
            if this.read.as_ref().is_none_or(|r| !r.whole) {
                this.show(read.clone(), cx);
            }
        });
    }

    /// Under the headline, which is there at once and read as if that were all.
    pub(super) fn still_reading(&self, cx: &App) -> Option<AnyElement> {
        let whole = self.read.as_ref().is_some_and(|r| r.whole);
        (!whole).then(|| muted("result-loading", t!("读取中…", "Loading…").into(), cx))
    }

    /// The whole history of `task`; `None` when the page is gone.
    async fn history(this: &WeakEntity<Self>, task: &str, cx: &mut AsyncApp) -> Option<Vec<Item>> {
        let (mut items, mut cursor) = (Vec::new(), None::<String>);
        for _ in 0..shipped::MAX_PAGES {
            let call = shipped::history_call(task, cursor.as_deref());
            let page = this.update(cx, |this, cx| this.call(&call, cx)).ok()?;
            let (more, next) = page
                .await
                .map(|v| shipped::read_page(&v))
                .unwrap_or_default();
            items.extend(more);
            cursor = next;
            if cursor.is_none() {
                break;
            }
        }
        Some(items)
    }
}
