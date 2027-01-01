//! Notes on the picture beside the chat (Luke 12/31): a click on a box or a line opens a small box to
//! write in, Enter puts the note with the message being written.

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Entity, EventEmitter, FontWeight, Global, KeyDownEvent,
    PathBuilder, Pixels, Point, SharedString, Size, Subscription, TestSupportExt as _, Window,
    canvas, div, point, px, size,
};

use super::fit::scale;
use super::layout::Rect;
use super::notes::{Note, Notes};
use super::page::PicturePage;
use super::regions;
use super::spots::{Area, Spot, around_words, hit};
use super::zoom::{Pair, Place};
use crate::t;
use crate::ui::tone::Tone;
use crate::ui::typing::{one_line_tall, sends};

/// A line is hit from so many px away.
const NEAR: f32 = 8.;
/// The side of a note's number.
const PIN: f32 = 22.;
/// The box to write in, its height as a guess: it grows with its words.
const BOX: Pair = (248., 72.);
const GAP: f32 = 10.;

/// A note was written: the keys go back to the message.
#[derive(Clone, Copy, Debug)]
pub struct Written;

impl EventEmitter<Written> for Notes {}

struct Kept(Entity<Notes>);

impl Global for Kept {}

/// The app's notes that wait to be sent, made on first use.
pub fn notes(cx: &mut App) -> Entity<Notes> {
    if let Some(kept) = cx.try_global::<Kept>() {
        return kept.0.clone();
    }
    let notes = cx.new(|_| Notes::default());
    cx.set_global(Kept(notes.clone()));
    notes
}

/// The note being written.
pub(super) struct Writing {
    what: String,
    input: Entity<TextareaState>,
    _sub: Subscription,
}

/// The picture as last laid out, to find what is under the pointer.
#[derive(Clone, Copy)]
struct View {
    place: Place,
    /// One unit of the picture, at its full size, in px.
    full: f32,
}

impl View {
    /// One unit of the picture, in px.
    fn unit(self) -> f32 {
        (self.place.scale * self.full).max(0.001)
    }

    /// A point of the picture's window, in units of the picture.
    fn inside(self, (x, y): Pair) -> Pair {
        let k = self.unit();
        ((x - self.place.at.0) / k, (y - self.place.at.1) / k)
    }

    fn on_screen(self, (x, y): Pair) -> Pair {
        let k = self.place.scale * self.full;
        (self.place.at.0 + x * k, self.place.at.1 + y * k)
    }
}

/// Top left of a box `own` large beside `spot` (left, top, right, bottom), inside the window.
fn beside(spot: (Pair, Pair), own: Pair, window: Pair) -> Pair {
    let ((left, top), (right, bottom)) = spot;
    let within = |at: f32, own: f32, window: f32| at.min(window - own - GAP).max(GAP);
    if right + GAP + own.0 + GAP <= window.0 {
        return (right + GAP, within(top, own.1, window.1));
    }
    let under = bottom + GAP;
    let y = if under + own.1 + GAP <= window.1 {
        under
    } else {
        top - GAP - own.1
    };
    (within(left, own.0, window.0), within(y, own.1, window.1))
}

impl PicturePage {
    fn view(&self, window: &Window) -> View {
        let full = match self.pixels() {
            Some(_) => 1.,
            None => scale(window),
        };
        View {
            place: self.placed(),
            full,
        }
    }

    /// The spot under a point of the app's window, a note's number counted to its spot.
    fn under(&self, at: Point<Pixels>, window: &Window, cx: &mut App) -> Option<usize> {
        let at = at - self.frame().origin;
        let at = (f32::from(at.x), f32::from(at.y));
        let view = self.view(window);
        let pins = self.pins(cx);
        let pinned = pins.into_iter().find(|(i, _)| {
            let (x, y) = pin_at(view, &self.spots[*i].area);
            (x..=x + PIN).contains(&at.0) && (y..=y + PIN).contains(&at.1)
        });
        if let Some((i, _)) = pinned {
            return Some(i);
        }
        if self.pixels().is_some() {
            return None; // anywhere else is a new place
        }
        hit(&self.spots, view.inside(at), NEAR / view.unit())
    }

    /// The places in a picture file that have a note or get one now.
    pub(super) fn places(&self, cx: &mut App) -> Vec<Spot> {
        let (Some(size), Some(about)) = (self.pixels(), self.about()) else {
            return Vec::new();
        };
        let kept = notes(cx);
        let kept = kept.read(cx).items().iter().filter(|n| n.about == about);
        let new = self.writing.as_ref().map(|w| w.what.as_str());
        let mut all: Vec<&str> = kept.map(|n| n.what.as_str()).collect();
        if let Some(new) = new.filter(|w| !all.contains(w)) {
            all.push(new);
        }
        all.into_iter()
            .filter_map(|what| regions::spot(what, size))
            .collect()
    }

    /// The place in a picture file just clicked or framed. None: it is beside the picture.
    fn new_place(
        &self,
        at: Point<Pixels>,
        framed: Option<(Point<Pixels>, Point<Pixels>)>,
        window: &Window,
    ) -> Option<String> {
        let size = self.pixels()?;
        let view = self.view(window);
        let inside = |at: Point<Pixels>| {
            let at = at - self.frame().origin;
            view.inside((f32::from(at.x), f32::from(at.y)))
        };
        if let Some((a, b)) = framed {
            return Some(regions::frame(inside(a), inside(b), size));
        }
        let at = inside(at);
        let on = (0. ..=size.0).contains(&at.0) && (0. ..=size.1).contains(&at.1);
        on.then(|| regions::point_at(at, size))
    }

    pub(super) fn frame_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some((_, to)) = &mut self.framing {
            *to = at;
            cx.notify();
        }
    }

    /// The spots that have a note, with its number.
    fn pins(&self, cx: &mut App) -> Vec<(usize, usize)> {
        let Some(about) = self.about() else {
            return Vec::new();
        };
        let all = notes(cx);
        let all = all.read(cx).items().iter().enumerate();
        let here = all.filter(|(_, n)| n.about == about);
        here.filter_map(|(k, n)| Some((self.spots.iter().position(|s| s.what == n.what)?, k + 1)))
            .collect()
    }

    pub(super) fn point_at(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let over = self.under(at, window, cx);
        if self.over != over {
            self.over = over;
            cx.notify();
        }
    }

    pub(super) fn clicked(
        &mut self,
        at: Point<Pixels>,
        framed: Option<(Point<Pixels>, Point<Pixels>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spot = (framed.is_none()).then(|| self.under(at, window, cx));
        let what = match spot.flatten() {
            Some(i) => Some(self.spots[i].what.clone()),
            None => self.new_place(at, framed, window),
        };
        self.put_away(cx);
        let (Some(what), Some(about)) = (what, self.about()) else {
            return;
        };
        let words = notes(cx).read(cx).on(&about, &what).map(str::to_owned);
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 5)
                .submit_on_enter(true)
                .placeholder(t!("写一句", "Write a note"))
                .default_value(words.unwrap_or_default())
        });
        let sub = cx.subscribe_in(&input, window, |this, input, ev, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) && sends(ev, input, window, cx) {
                this.put_away(cx);
                notes(cx).update(cx, |_, cx| cx.emit(Written));
            }
        });
        // After the click that opened it is done.
        let focus = input.clone();
        cx.defer_in(window, move |_, window, cx| {
            focus.update(cx, |s, cx| s.focus(window, cx));
        });
        self.writing = Some(Writing {
            what,
            input,
            _sub: sub,
        });
        cx.notify();
    }

    /// Closes the box and keeps what it says. An emptied one takes its note off.
    pub fn put_away(&mut self, cx: &mut Context<Self>) {
        let (Some(w), Some(about)) = (self.writing.take(), self.about()) else {
            return;
        };
        let words = w.input.read(cx).value().to_string();
        let note = Note {
            about,
            what: w.what,
            words,
        };
        notes(cx).update(cx, |n, cx| {
            n.put(note);
            cx.notify();
        });
        cx.notify();
    }

    /// Esc: what was typed is not wanted.
    fn drop_writing(&mut self, cx: &mut Context<Self>) {
        self.writing = None;
        notes(cx).update(cx, |_, cx| cx.emit(Written));
        cx.notify();
    }

    /// What lies over the picture: the marked spots, the numbers and the box.
    pub(super) fn over_it(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let view = self.view(window);
        let writing = self.writing.as_ref().map(|w| w.what.as_str());
        let written = self
            .spots
            .iter()
            .position(|s| Some(s.what.as_str()) == writing);
        let mut marked: Vec<(usize, f32)> = written.map(|i| (i, 1.)).into_iter().collect();
        if let Some(i) = self
            .over
            .filter(|i| Some(*i) != written && *i < self.spots.len())
        {
            marked.push((i, 0.6));
        }
        // Only the frame shows which part a note is on; a box is there anyway.
        for (i, _) in self.pins(cx) {
            let framed = matches!(self.spots[i].area, Area::Frame(_)) && self.pixels().is_some();
            if framed && !marked.iter().any(|(m, _)| *m == i) {
                marked.push((i, 0.8));
            }
        }
        let marks: Vec<AnyElement> = marked
            .into_iter()
            .map(|(i, strong)| mark(view, &self.spots[i].area, strong, cx))
            .collect();
        let pins: Vec<AnyElement> = self
            .pins(cx)
            .into_iter()
            .map(|(i, number)| pin(pin_at(view, &self.spots[i].area), number, cx))
            .collect();
        let framing = self.framing.filter(|(a, b)| a != b).map(|(a, b)| {
            let of = |at: Point<Pixels>| {
                let at = at - self.frame().origin;
                view.inside((f32::from(at.x), f32::from(at.y)))
            };
            mark(view, &Area::Frame(Rect::between(of(a), of(b))), 1., cx)
        });
        let all: Size<Pixels> = self.frame().size;
        let window = (f32::from(all.width), f32::from(all.height));
        let writing = self.writing.as_ref().zip(written).map(|(w, i)| {
            let r = self.spots[i].area.rect();
            let spot = (
                view.on_screen((r.x, r.y)),
                view.on_screen((r.right(), r.bottom())),
            );
            write_box(w, beside(spot, BOX, window), cx)
        });
        div()
            .relative()
            .size_full()
            .children(marks)
            .children(framing)
            .children(pins)
            .children(writing)
            .into_any_element()
    }
}

/// At the upper right corner, half outside, so that it covers no words.
fn pin_at(view: View, area: &Area) -> Pair {
    let r = area.rect();
    let (x, y) = view.on_screen((r.right(), r.y));
    if r.w <= 0. && r.h <= 0. {
        return (x, y - PIN); // its sharp corner on the point
    }
    (x - PIN / 3., y - PIN * 0.7)
}

fn pin((x, y): Pair, number: usize, cx: &App) -> AnyElement {
    div()
        .id(SharedString::from(format!("diagram-note-{number}")))
        .test_support()
        .absolute()
        .left(px(x))
        .top(px(y))
        .size(px(PIN))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(PIN / 2.))
        .rounded_bl(px(3.))
        .bg(Tone::Series(0).hsla(cx))
        .text_color(Tone::Background.hsla(cx))
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .child(number.to_string())
        .into_any_element()
}

fn mark(view: View, area: &Area, strong: f32, cx: &App) -> AnyElement {
    let blue = Tone::Series(0).hsla(cx).opacity(strong);
    let around = |r: Rect| {
        let (x, y) = view.on_screen((r.x, r.y));
        let (right, bottom) = view.on_screen((r.right(), r.bottom()));
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .w(px(right - x))
            .h(px(bottom - y))
            .rounded(px(4.))
            .border_2()
            .border_color(blue)
    };
    let (points, words) = match area {
        Area::Box(r) | Area::Frame(r) => return around(*r).into_any_element(),
        Area::Line(points, words) => (around_words(points, *words), words.map(around)),
    };
    let line = canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window, _| {
            let at = |p: &Pair| {
                let (x, y) = view.on_screen(*p);
                bounds.origin + point(px(x), px(y))
            };
            let mut b = PathBuilder::stroke(px(2.5));
            for (from, to) in &points {
                b.move_to(at(from));
                b.line_to(at(to));
            }
            if let Ok(path) = b.build() {
                window.paint_path(path, blue);
            }
        },
    );
    let line = line.absolute().top_0().left_0().size_full();
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(line)
        .children(words)
        .into_any_element()
}

fn write_box(w: &Writing, (x, y): Pair, cx: &Context<PicturePage>) -> AnyElement {
    let key = |s: &'static str| div().child(s);
    v_flex()
        .id("diagram-note-box")
        .test_support()
        .aria_label(SharedString::from(w.what.clone()))
        .occlude()
        // A press here neither drags the picture nor takes the keys from the box.
        .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
            if ev.keystroke.key == "escape" {
                cx.stop_propagation();
                this.drop_writing(cx);
            }
        }))
        .absolute()
        .left(px(x))
        .top(px(y))
        .w(px(BOX.0))
        .p_2()
        .gap_1()
        .rounded_lg()
        .border_1()
        .border_color(Tone::Muted.hsla(cx).opacity(0.6))
        .bg(Tone::Surface.hsla(cx))
        .shadow_lg()
        .child(
            div()
                .id("diagram-note-input")
                .test_support()
                .rounded_md()
                .bg(Tone::Background.hsla(cx))
                .child(one_line_tall(&w.input)),
        )
        .child(
            h_flex()
                .justify_between()
                .text_xs()
                .text_color(Tone::Muted.hsla(cx))
                .child(key(t!("回车 记下", "Enter: keep")))
                .child(key(t!("esc 不要了", "esc: discard"))),
        )
        .into_any_element()
}

/// The room of the picture's window, for what lies over it.
pub(super) fn room(bounds: Bounds<Pixels>) -> Size<gpui_kit::AvailableSpace> {
    size(bounds.size.width, bounds.size.height).map(gpui_kit::AvailableSpace::Definite)
}

#[cfg(test)]
mod tests {
    use super::beside;

    #[test]
    fn the_box_stands_beside_its_spot_and_inside_the_window() {
        let at = |x, y| beside(((x, y), (x + 80., y + 30.)), (240., 70.), (500., 400.));
        assert_eq!(at(20., 100.), (110., 100.));
        // No room at the right: under it, or over it at the bottom.
        assert_eq!(at(300., 100.), (250., 140.));
        assert_eq!(at(300., 360.), (250., 280.));
        assert_eq!(at(20., 390.), (110., 320.));
        assert_eq!(at(20., -40.), (110., 10.));
    }
}
