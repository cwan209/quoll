//! A copy of a picture with the notes' numbers on it, for Quoll: told only "25% from the left" it
//! looks for the place, and a number in the picture is read at once.

use std::fs::DirBuilder;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use image::{ImageReader, Limits, Rgba, RgbaImage};

use super::layout::Rect;
use super::regions::area;
use super::spots::Area;

const BLUE: Rgba<u8> = Rgba([37, 99, 235, 255]);
const WHITE: Rgba<u8> = Rgba([255, 255, 255, 255]);
/// No picture shown here is larger (`page::MOST_SIDE`), but many are long.
const MOST_MEMORY: u64 = 1024 * 1024 * 1024;

/// The digits, 3 wide and 5 high, a row to three bits.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// Where the copies are: not among the images the person adds, which come back to the message box.
#[must_use]
pub fn dir(images: &Path) -> PathBuf {
    images.join("noted")
}

/// Saves the copy in `to` and says where. `places`: each note's number and its words for the place.
#[must_use]
pub fn copy(picture: &Path, places: &[(usize, String)], to: &Path) -> Option<PathBuf> {
    let mut reader = ImageReader::open(picture)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MOST_MEMORY);
    reader.limits(limits);
    let mut image = reader.decode().ok()?.into_rgba8();
    draw(&mut image, places);
    let mut make = DirBuilder::new();
    make.recursive(true).mode(0o700).create(to).ok()?;
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let number = places.first().map_or(0, |(n, _)| *n);
    let path = to.join(format!("{}-{number}.png", ms.as_millis()));
    image.save(&path).ok()?;
    Some(path)
}

#[allow(clippy::cast_precision_loss)] // pixels of a picture
fn draw(image: &mut RgbaImage, places: &[(usize, String)]) {
    let size = (image.width() as f32, image.height() as f32);
    // A long picture is made smaller before it is read, its numbers with it.
    let tall = (size.0.max(size.1) / 28.).max(20.);
    let thick = (tall / 8.).max(2.);
    let found = places
        .iter()
        .filter_map(|(n, what)| Some((*n, area(what, size)?)));
    for (number, at) in found {
        let r = at.rect();
        if matches!(at, Area::Frame(_)) {
            let (w, h) = (r.w.max(thick), r.h.max(thick));
            for edge in [
                Rect { h: thick, w, ..r },
                Rect { w: thick, h, ..r },
                Rect {
                    y: r.y + h - thick,
                    h: thick,
                    w,
                    ..r
                },
                Rect {
                    x: r.x + w - thick,
                    w: thick,
                    h,
                    ..r
                },
            ] {
                fill(image, edge, BLUE);
            }
        }
        // A frame's number stands in its corner; a point's beside it, so that it hides nothing.
        let digits = number.to_string();
        let wide = tall * (0.5 + 0.5 * digits.len() as f32);
        let framed = matches!(at, Area::Frame(_));
        let x = if framed { r.x } else { r.x + tall * 0.4 };
        let y = if framed { r.y } else { r.y - tall * 1.4 };
        let tag = Rect {
            x: x.clamp(0., (size.0 - wide).max(0.)),
            y: y.clamp(0., (size.1 - tall).max(0.)),
            w: wide,
            h: tall,
        };
        if !framed {
            let dot = |d: f32| Rect {
                x: r.x - d / 2.,
                y: r.y - d / 2.,
                w: d,
                h: d,
            };
            fill(image, dot(thick * 3.), WHITE);
            fill(image, dot(thick * 2.), BLUE);
        }
        fill(image, tag, BLUE);
        let dot = tall / 8.;
        for (i, c) in digits.bytes().enumerate() {
            let left = tag.x + tall * (0.31 + 0.5 * i as f32);
            digit(image, c - b'0', (left, tag.y + tall * 0.19), dot);
        }
    }
}

#[allow(clippy::cast_precision_loss)] // 0 to 4
fn digit(image: &mut RgbaImage, which: u8, at: (f32, f32), dot: f32) {
    for (row, bits) in DIGITS[usize::from(which) % 10].iter().enumerate() {
        for column in (0..3_usize).filter(|c| bits & (4 >> c) != 0) {
            let x = at.0 + column as f32 * dot;
            let y = at.1 + row as f32 * dot;
            fill(
                image,
                Rect {
                    x,
                    y,
                    w: dot,
                    h: dot,
                },
                WHITE,
            );
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // held inside the picture
fn fill(image: &mut RgbaImage, r: Rect, colour: Rgba<u8>) {
    let pixel = |at: f32, all: u32| (at.round().max(0.) as u32).min(all);
    let (width, height) = image.dimensions();
    for y in pixel(r.y, height)..pixel(r.y + r.h, height) {
        for x in pixel(r.x, width)..pixel(r.x + r.w, width) {
            image.put_pixel(x, y, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_copy_has_the_numbers_and_the_picture_stays_as_it_was() {
        let home = tempfile::tempdir().unwrap();
        let from = home.path().join("ui.png");
        RgbaImage::from_pixel(400, 200, WHITE).save(&from).unwrap();
        let before = std::fs::read(&from).unwrap();
        let places = [
            (1, "点 (25.0%, 50.0%)".to_owned()),
            (12, "框 (50.0%, 50.0%) 到 (75.0%, 90.0%)".to_owned()),
            (3, "点 (100.0%, 0.0%)".to_owned()),
        ];
        let to = dir(home.path());
        let copy = copy(&from, &places, &to).unwrap();
        assert_eq!(copy.parent(), Some(&*to));
        let image = image::open(copy).unwrap().into_rgba8();
        assert_eq!(image.dimensions(), (400, 200));
        // The point, the frame's far corner; and nothing between them.
        assert_eq!(*image.get_pixel(100, 100), BLUE);
        assert_eq!(*image.get_pixel(299, 179), BLUE);
        assert_eq!(*image.get_pixel(280, 160), WHITE);
        assert_eq!(*image.get_pixel(100, 150), WHITE);
        assert_eq!(std::fs::read(&from).unwrap(), before);
    }

    #[test]
    fn a_file_that_is_no_picture_has_no_copy() {
        let home = tempfile::tempdir().unwrap();
        let from = home.path().join("ui.png");
        std::fs::write(&from, "text").unwrap();
        assert_eq!(copy(&from, &[], home.path()), None);
    }
}
