//! The pictures of one text, read when it is first drawn and let go with it. The app's own cache
//! keeps every picture by its path until the app quits: a screenshot an agent took again showed the
//! old one, and each frame of an animation stayed in memory (1 GB for 20 seconds, 12/23).
//!
//! A chart or a drawing often has no ground of its own: its black lines are gone on the dark theme,
//! so there it gets a white one.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Entity, EntityId, Global, ImageId, ImageSource, RenderImage, Resource,
    RetainAllImageCache, SharedUri,
};
use image::{Frame, RgbaImage};

/// What a text has read. A text view keeps asking through the source it was last drawn with, so
/// what is behind it changes, not it.
struct Pictures {
    read: Entity<RetainAllImageCache>,
    /// Those asked for on the dark theme: on a white ground, or none when it needs no other.
    grounded: HashMap<ImageId, Option<Arc<RenderImage>>>,
}

impl Pictures {
    fn new(cx: &mut Context<Self>) -> Self {
        cx.on_release(Self::let_go).detach();
        Self {
            read: RetainAllImageCache::new(cx),
            grounded: HashMap::new(),
        }
    }

    fn let_go(&mut self, cx: &mut App) {
        for (_, picture) in self.grounded.drain() {
            if let Some(picture) = picture {
                cx.drop_image(picture, None);
            }
        }
    }

    fn on_dark(&mut self, picture: Arc<RenderImage>, times: u32) -> Arc<RenderImage> {
        let grounded = self.grounded.entry(picture.id);
        let grounded = grounded.or_insert_with(|| on_white(&picture, times));
        grounded.clone().unwrap_or(picture)
    }
}

#[derive(Default)]
struct Held(HashMap<EntityId, Entity<Pictures>>);

impl Global for Held {}

/// Gives `text` pictures of its own, for as long as it lives.
pub fn hold<T: 'static>(text: &Entity<T>, cx: &mut App) {
    let id = text.entity_id();
    let pictures = cx.new(Pictures::new);
    cx.default_global::<Held>().0.insert(id, pictures);
    cx.observe_release(text, move |_, cx| {
        cx.update_global(|held: &mut Held, _| held.0.remove(&id));
    })
    .detach();
}

/// Lets go of what a text out of sight has read: it is read again when the text is drawn next.
pub fn drop_read(text: EntityId, cx: &mut App) {
    if let Some(held) = held(text, cx) {
        held.update(cx, |held, cx| {
            if !held.read.read(cx).is_empty() {
                held.read = RetainAllImageCache::new(cx);
                held.let_go(cx);
            }
        });
    }
}

fn held(text: EntityId, cx: &App) -> Option<Entity<Pictures>> {
    cx.try_global::<Held>()?.0.get(&text).cloned()
}

/// `source` with its files read into what [`hold`] gave the text. Not `Div::image_cache`: a text
/// view asks for its pictures while it is measured, when no cache is set.
pub fn own(
    text: EntityId,
    source: impl Fn(&SharedUri) -> ImageSource + Send + Sync + 'static,
    cx: &App,
) -> impl Fn(&SharedUri) -> ImageSource + Send + Sync + 'static {
    let held = held(text, cx);
    move |uri| through(held.as_ref(), source(uri))
}

/// The picture at `path`, read into what [`hold`] gave the text.
#[must_use]
pub fn file(text: EntityId, path: &Path, cx: &App) -> ImageSource {
    let file = Resource::Path(path.into());
    through(held(text, cx).as_ref(), ImageSource::Resource(file))
}

fn through(held: Option<&Entity<Pictures>>, source: ImageSource) -> ImageSource {
    match (source, held.cloned()) {
        (ImageSource::Resource(file), Some(held)) => {
            // An SVG is drawn at twice its size, and only gpui can say so of a picture.
            let svg = matches!(&file, Resource::Path(p) if is_svg(p));
            let times = if svg { 2 } else { 1 };
            ImageSource::Custom(Arc::new(move |window, cx| {
                let read = held.read(cx).read.clone();
                let read = read.update(cx, |read, cx| read.load(&file, window, cx))?;
                Some(read.map(|picture| {
                    if cx.theme().is_dark() {
                        held.update(cx, |held, _| held.on_dark(picture, times))
                    } else {
                        picture
                    }
                }))
            }))
        }
        (other, _) => other,
    }
}

#[must_use]
pub fn is_svg(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// How many pixels are looked at to tell what a picture is.
const LOOKED_AT: usize = 100_000;

/// Much of it see-through and something of the rest nearly black: not to be read on black. A
/// screenshot with round corners, or light lines made for the dark, stay as they are.
fn needs_ground(bgra: &[u8]) -> bool {
    let (mut all, mut clear, mut black) = (0_usize, 0_usize, 0_usize);
    let step = (bgra.len() / 4).div_ceil(LOOKED_AT).max(1);
    for p in bgra.as_chunks::<4>().0.iter().step_by(step) {
        all += 1;
        if p[3] < 128 {
            clear += 1;
        } else if p[..3].iter().all(|c| *c < 80) {
            black += 1;
        }
    }
    clear * 4 > all && black * 50 > all - clear
}

/// `picture` is drawn at `times` the size it shows.
fn on_white(picture: &RenderImage, times: u32) -> Option<Arc<RenderImage>> {
    if !needs_ground(picture.as_bytes(0)?) {
        return None;
    }
    let mut frames = Vec::new();
    for n in 0..picture.frame_count() {
        let size = picture.size(n);
        let (w, h) = (
            u32::try_from(size.width.0).ok()?,
            u32::try_from(size.height.0).ok()?,
        );
        let mut frame = RgbaImage::from_raw(w, h, picture.as_bytes(n)?.to_vec())?;
        for p in frame.pixels_mut() {
            let [.., a] = p.0;
            let blend = |c: u8| 255 - u16::from(255 - c) * u16::from(a) / 255;
            p.0 = p.0.map(|c| u8::try_from(blend(c)).unwrap_or(u8::MAX));
            p.0[3] = u8::MAX;
        }
        if times > 1 {
            frame = image::imageops::thumbnail(&frame, w.div_ceil(times), h.div_ceil(times));
        }
        frames.push(Frame::from_parts(frame, 0, 0, picture.delay(n)));
    }
    Some(Arc::new(RenderImage::new(frames)))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gpui_kit::{Empty, TestAppContext, Window};

    use super::*;

    fn draw(path: &Path, shade: u8) {
        image::GrayImage::from_pixel(2, 2, image::Luma([shade]))
            .save(path)
            .unwrap();
    }

    #[test]
    fn a_drawing_without_a_ground_gets_a_white_one() {
        let picture = |ink: [u8; 4], share: u32| {
            RgbaImage::from_fn(10, 10, |_, y| {
                image::Rgba(if y < share { ink } else { [0, 0, 0, 0] })
            })
        };
        let grounded = |p: RgbaImage| on_white(&RenderImage::new(vec![Frame::new(p)]), 1);
        let black = grounded(picture([0, 0, 0, 255], 2)).unwrap();
        let bytes = black.as_bytes(0).unwrap();
        assert_eq!(
            (&bytes[..4], &bytes[396..]),
            (&[0, 0, 0, 255][..], &[255; 4][..])
        );
        // Made for the dark, a window with a shadow, and one that fills its frame.
        assert!(grounded(picture([240, 240, 240, 255], 2)).is_none());
        assert!(grounded(picture([0, 0, 0, 255], 9)).is_none());
        assert!(grounded(picture([0, 0, 0, 255], 10)).is_none());
    }

    /// Draws the picture of a text and keeps its first byte.
    struct View {
        text: EntityId,
        path: PathBuf,
        shade: Option<u8>,
    }

    impl Render for View {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            if let ImageSource::Custom(read) = file(self.text, &self.path, cx) {
                let image = read(window, cx).map(Result::unwrap);
                self.shade = image.map(|i| i.as_bytes(0).unwrap()[0]);
            }
            Empty
        }
    }

    fn shade(text: EntityId, path: &Path, cx: &mut TestAppContext) -> Option<u8> {
        let path = path.to_owned();
        let shade = None;
        let (view, cx) = cx.add_window_view(|_, _| View { text, path, shade });
        for _ in 0..2 {
            cx.run_until_parked();
            view.update(cx, |_, cx| cx.notify());
        }
        cx.run_until_parked();
        view.read_with(cx, |v, _| v.shade)
    }

    #[gpui_kit::test]
    fn a_picture_drawn_again_shows_in_the_next_text_and_after_a_rest(cx: &mut TestAppContext) {
        cx.update(gpui_kit::component::init);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("shot.png");
        let text = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let text = cx.new(|_| ());
                hold(&text, cx);
                text
            })
        };
        draw(&path, 10);
        let old = text(cx);
        assert_eq!(shade(old.entity_id(), &path, cx), Some(10));
        draw(&path, 200);
        let new = text(cx);
        assert_eq!(shade(new.entity_id(), &path, cx), Some(200));
        assert_eq!(
            shade(old.entity_id(), &path, cx),
            Some(10),
            "as it was then"
        );
        cx.update(|cx| drop_read(old.entity_id(), cx));
        assert_eq!(shade(old.entity_id(), &path, cx), Some(200));
        let id = new.entity_id();
        cx.update(|_| drop(new));
        cx.run_until_parked();
        assert!(cx.update(|cx| held(id, cx)).is_none());
    }
}
