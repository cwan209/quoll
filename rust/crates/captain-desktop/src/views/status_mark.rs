//! A task's state on screen: its mark ([`StatusMark`]) and its subtasks as parts of a bar or
//! ring ([`steps`], [`around`]).

use gpui_kit::{App, ElementId, IntoElement, Pixels, RenderOnce, Window};

use super::status::{Status, counting, done_of};
use crate::store::model::{Data, Delivery, Node};
use crate::ui::progress::Segment;
use crate::ui::status_ring::{Ring, StatusRing};
use crate::ui::tone::Tone;

/// How strongly a task that is being archived still shows: its grey words must stay readable.
pub const FADED: f32 = 0.65;

/// The mark of a task's state, as large as the text beside it unless told otherwise. `id` names one mark on the page
/// (`("sidebar-mark", task)`), so that its ✓ bounces when the task becomes done.
#[derive(Debug, IntoElement)]
pub struct StatusMark(StatusRing);

impl StatusMark {
    pub fn new(id: impl Into<ElementId>, status: Status) -> Self {
        Self(StatusRing::new(id, ring(status)))
    }

    /// A finished task whose PR is still open does not look as if all was over.
    #[must_use]
    pub fn until_merged(id: impl Into<ElementId>, status: Status, prs: Delivery) -> Self {
        Self(StatusRing::new(id, with_prs(status, prs)))
    }

    #[must_use]
    pub fn size(self, size: Pixels) -> Self {
        Self(self.0.size(size))
    }
}

impl RenderOnce for StatusMark {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.0
    }
}

/// A tick beside "CI failed · no agent" read as if that was fine (Luke's photo, 12/30).
fn with_prs(status: Status, prs: Delivery) -> Ring {
    match (ring(status), prs) {
        (Ring::Done, Delivery::Open) => Ring::DoneNotIn,
        (Ring::Done, Delivery::Stuck) => Ring::DoneStuck,
        (ring, _) => ring,
    }
}

/// One mark for all that work goes on in and one for all whose turn has not come: the words beside
/// them say which.
fn ring(status: Status) -> Ring {
    match status {
        Status::NeedsYou => Ring::NeedsYou,
        Status::Running
        | Status::Preparing
        | Status::Verifying
        | Status::PlanCheck
        | Status::Planning => Ring::Running,
        Status::Blocked | Status::Draft | Status::Todo => Ring::Later,
        // Someone was at it and stopped.
        Status::Idle => Ring::Todo,
        Status::Failed => Ring::Failed,
        Status::Paused => Ring::Paused,
        Status::Done => Ring::Done,
        Status::Cancelled => Ring::Cancelled,
        Status::Option => Ring::Option,
        Status::Archived | Status::Archiving => Ring::Archived,
    }
}

/// One part per subtask of `id`, for a bar or a ring of `ui::progress`; the task itself when it has none.
/// Cancelled subtasks and options not taken are no part of the work, so they are left out.
#[must_use]
pub fn steps(d: &Data, id: &str) -> Vec<Segment> {
    let part = |n: &Node| counting(d, n).map(|status| step(status, share(d, n)));
    let kids: Vec<Segment> = d.children(id).filter_map(part).collect();
    if kids.is_empty() {
        d.node(id).and_then(part).into_iter().collect()
    } else {
        kids
    }
}

/// The subtasks of `id` as a ring around its mark; None where the mark alone says as much: a full
/// ring is no more than the tick, and an empty one no more than the dot.
#[must_use]
pub fn around(d: &Data, id: &str, status: Status) -> Option<Vec<Segment>> {
    let parts = steps(d, id);
    let still = status.is_later() || status == Status::Cancelled;
    let empty = still && parts.iter().all(|p| p.filled <= 0.);
    (status != Status::Done && !empty).then_some(parts)
}

/// The share of a task's own subtasks that is done, when it has any.
#[allow(clippy::cast_precision_loss)] // subtask counts are far below f32's exact range.
fn share(d: &Data, n: &Node) -> Option<f32> {
    done_of(d, n).map(|(done, total)| done as f32 / total as f32)
}

/// Nobody knows how far an agent has come, so a task without subtasks fills by stage: at work
/// half, being checked most, done all.
fn step(status: Status, share: Option<f32>) -> Segment {
    match status {
        Status::Done => Segment::new(Tone::Success, 1.),
        Status::NeedsYou => Segment::new(Tone::Waiting, 1.),
        Status::Failed => Segment::new(Tone::Failed, 1.),
        Status::Verifying => Segment::new(Tone::Running, 0.85),
        // A little even before the first subtask is done, so that it shows as begun.
        Status::Running => Segment::new(Tone::Running, share.map_or(0.5, |s| s.max(0.12))),
        // As far as it came, but not in the colour of work: nobody is at it.
        Status::Idle => Segment::new(Tone::Muted, share.map_or(0.5, |s| s.max(0.12))),
        Status::Preparing | Status::Planning | Status::PlanCheck => {
            Segment::new(Tone::Running, 0.12)
        }
        _ => Segment::new(Tone::Running, share.unwrap_or(0.)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, parent: Option<&str>, state: &str) -> Node {
        Node {
            id: id.into(),
            parent_id: parent.map(Into::into),
            display_state: state.into(),
            ..Node::default()
        }
    }

    #[test]
    fn what_has_a_quiet_name_has_the_dot_and_what_stopped_has_not() {
        for s in [Status::Blocked, Status::Draft, Status::Todo] {
            assert!(s.is_later() && ring(s) == Ring::Later, "{s:?}");
        }
        for s in [
            Status::Idle,
            Status::Paused,
            Status::Failed,
            Status::NeedsYou,
        ] {
            assert!(!s.is_later() && ring(s) != Ring::Later, "{s:?}");
        }
    }

    #[test]
    fn only_finished_work_is_marked_by_its_prs() {
        let of = |prs| with_prs(Status::Done, prs);
        assert_eq!(of(Delivery::Over), Ring::Done);
        assert_eq!(of(Delivery::Open), Ring::DoneNotIn);
        assert_eq!(of(Delivery::Stuck), Ring::DoneStuck);
        for s in [Status::Running, Status::NeedsYou, Status::Verifying] {
            assert_eq!(with_prs(s, Delivery::Stuck), ring(s));
        }
    }

    #[test]
    fn a_bar_has_one_part_per_subtask_that_counts() {
        let d = Data {
            nodes: vec![
                node("t", None, "running"),
                node("a", Some("t"), "done"),
                node("b", Some("t"), "running"),
                node("c", Some("t"), "cancelled"),
                node("d", Some("t"), "todo"),
            ],
            ..Data::default()
        };
        let part = Segment::new;
        assert_eq!(
            steps(&d, "t"),
            [
                part(Tone::Success, 1.),
                part(Tone::Running, 0.5),
                part(Tone::Running, 0.)
            ]
        );
        assert_eq!(steps(&d, "a"), [part(Tone::Success, 1.)]);
        assert!(steps(&d, "gone").is_empty());
        assert_eq!(step(Status::Idle, None), part(Tone::Muted, 0.5));
    }

    #[test]
    fn a_ring_is_left_out_where_the_mark_says_as_much() {
        let tree = |a: &str| Data {
            nodes: vec![
                node("t", None, "todo"),
                node("a", Some("t"), a),
                node("b", Some("t"), "todo"),
            ],
            ..Data::default()
        };
        let begun = tree("done");
        assert!(around(&begun, "t", Status::Done).is_none());
        for s in [Status::Todo, Status::NeedsYou, Status::Idle] {
            assert_eq!(around(&begun, "t", s).map(|p| p.len()), Some(2), "{s:?}");
        }
        let fresh = tree("todo");
        assert!(around(&fresh, "t", Status::Todo).is_none());
        assert!(around(&fresh, "t", Status::Cancelled).is_none());
        assert!(around(&fresh, "t", Status::NeedsYou).is_some());
    }

    #[test]
    fn the_count_is_of_the_bars_parts_not_of_every_level() {
        let mut d = Data {
            nodes: vec![
                node("t", None, "running"),
                node("a", Some("t"), "done"),
                node("a1", Some("a"), "done"),
                node("b", Some("t"), "running"),
                node("c", Some("t"), "cancelled"),
            ],
            ..Data::default()
        };
        // As the daemon counts: a, a1, b and c.
        (d.nodes[0].badges.done, d.nodes[0].badges.total) = (2, 4);
        (d.nodes[1].badges.done, d.nodes[1].badges.total) = (1, 1);
        assert_eq!(done_of(&d, &d.nodes[0]), Some((1, 2)));
        assert_eq!(steps(&d, "t").len(), 2);
        assert_eq!(done_of(&d, &d.nodes[1]), Some((1, 1)));
        assert_eq!(done_of(&d, &d.nodes[3]), None);
    }
}
