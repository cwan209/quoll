//! Posts what `notes` finds (cards gathered for a moment, finished tasks once all work is done) as system notifications, follows a click on one, and keeps the Dock
//! badge at the needs-you count, from the store's pushes (nothing polls).

use std::time::Duration;

use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, SharedString, Subscription, SystemNotification,
    Task,
};

use super::notes::{self, Note};
use super::routes::Route;
use super::{dock, nav};
use crate::store::model::Data;
use crate::views::sidebar::kept;

/// What comes within this time shares a note: three cards in a row rang three times. Also the gap
/// between one task's end and the next one's start, in which nobody is at work.
pub const GATHER: Duration = Duration::from_secs(5);

pub struct Notifier {
    seen: Data,
    /// Cards not told yet.
    asks: Vec<String>,
    /// Main tasks that finished, not told yet: they wait until nobody is at work any more, since
    /// nothing stands still for the person meanwhile.
    done: Vec<String>,
    gathering: Option<Task<()>>,
    badge: Option<String>,
    _sub: Subscription,
}

impl std::fmt::Debug for Notifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Notifier")
            .field("badge", &self.badge)
            .finish_non_exhaustive()
    }
}

impl Notifier {
    fn update(&mut self, cx: &mut Context<Self>) {
        let now = nav::store(cx).read(cx).data().clone();
        if !self.seen.loaded && now.loaded {
            if let Some(file) = cx.try_global::<super::closed::File>() {
                file.write();
            }
            super::permission::look(cx);
            // Told while the app was closed; from here on the app shows them.
            for tag in notes::told_while_closed(&now) {
                cx.dismiss_system_notification(&tag).detach();
            }
        }
        let new = notes::changes(&self.seen, &now);
        for note in new.failed {
            show(note, cx);
        }
        self.asks.extend(new.asks);
        self.done.extend(new.done);
        if !self.asks.is_empty() || (!self.done.is_empty() && !notes::at_work(&now)) {
            self.gather(cx);
        }
        for tag in notes::settled(&self.seen, &now) {
            cx.dismiss_system_notification(&tag).detach();
        }
        let badge = notes::badge(&now);
        if badge != self.badge {
            dock::set_badge(badge.as_deref());
            self.badge = badge;
        }
        self.seen = now;
    }

    fn gather(&mut self, cx: &mut Context<Self>) {
        if self.gathering.is_some() {
            return;
        }
        self.gathering = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(GATHER).await;
            let _ = this.update(cx, |this, cx| {
                this.gathering = None;
                this.tell(cx);
            });
        }));
    }

    fn tell(&mut self, cx: &mut Context<Self>) {
        let asks = std::mem::take(&mut self.asks);
        // Those answered meanwhile have no card any more.
        if let Some((note, _)) = notes::waiting(&self.seen, &asks) {
            show(note, cx);
        }
        if notes::at_work(&self.seen) {
            return;
        }
        let mut done = std::mem::take(&mut self.done);
        done.retain(|id| !kept::is_seen(id, cx) && !is_open(&self.seen, id, cx));
        if let Some(note) = notes::finished(&self.seen, &done) {
            show(note, cx);
        }
    }
}

/// Whether the person has the page of the main task `root` before them.
fn is_open(d: &Data, root: &str, cx: &App) -> bool {
    let at = nav::navigator(cx).read(cx).current();
    cx.active_window().is_some() && matches!(at, Route::Task { id, .. } if d.root_of(id) == root)
}

fn show(note: Note, cx: &App) {
    cx.show_system_notification(SystemNotification {
        tag: SharedString::from(note.tag),
        title: SharedString::from(note.title),
        body: SharedString::from(note.body),
        actions: Vec::new(),
    });
}

/// Held as a global so the notifier lives as long as the app.
struct Running {
    _notifier: Entity<Notifier>,
}

impl Global for Running {}

/// Starts watching the store. Call after `nav::install`.
pub fn start(cx: &mut App) -> Entity<Notifier> {
    let store = nav::store(cx);
    cx.on_system_notification_response(|r, cx| {
        // Spawned: gpui calls this outside an update, so what it changes would show only with the
        // next event.
        cx.spawn(async move |cx| {
            cx.update(|cx| {
                cx.activate(true);
                let to = notes::target(&r.tag, nav::store(cx).read(cx).data());
                nav::unless_asking(cx, move |cx| nav::go(to, cx));
            });
        })
        .detach();
    });
    let notifier = cx.new(|cx| Notifier {
        seen: Data::default(),
        asks: Vec::new(),
        done: Vec::new(),
        gathering: None,
        badge: None,
        _sub: cx.observe(&store, |this: &mut Notifier, _, cx| this.update(cx)),
    });
    cx.set_global(Running {
        _notifier: notifier.clone(),
    });
    notifier
}
