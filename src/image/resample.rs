//! Port of `gdImageCopyResampled()` of the GD library: a copy of a part of an
//! image in another size. Each pixel is the average of the pixels below it.

use image::{Rgba, RgbaImage};

use super::shape::{Area, Step};

/// The alpha value of a transparent pixel in GD. An opaque one is 0.
const TRANSPARENT: u8 = 127;
/// `Color::transparent()`.
const NOTHING: Rgba<u8> = Rgba([255, 255, 255, 0]);

/// The pixels below one pixel of the copy in one direction, with the part of
/// each that counts.
type Below = Vec<(u32, f64)>;

/// The pixels of the original for each column or row of the copy.
fn portions(length: u32, start: i64, source: u32) -> Vec<Below> {
    let scale = |position: u32| f64::from(position) * f64::from(source) / f64::from(length);
    (0..length)
        .map(|position| below(scale(position), scale(position + 1), start))
        .collect()
}

fn below(from: f64, to: f64, start: i64) -> Below {
    let mut below = Vec::new();
    let (first, last) = (from.floor(), to.floor());
    let mut position = from;
    loop {
        let floor = position.floor();
        #[expect(clippy::float_cmp, reason = "whole numbers")]
        let portion = if floor == first {
            (1.0 - (position - floor)).min(to - from)
        } else if floor == last {
            to - last
        } else {
            1.0
        };
        #[expect(clippy::cast_possible_truncation, reason = "a column or a row")]
        let index = u32::try_from(floor as i64 + start).unwrap_or(u32::MAX);
        below.push((index, portion));
        position = floor + 1.0;
        if position >= to {
            return below;
        }
    }
}

/// The alpha value as GD keeps it, in 7 bits.
const fn to_gd(alpha: u8) -> u8 {
    TRANSPARENT - (alpha >> 1)
}

/// The alpha value of a file.
const fn from_gd(alpha: u8) -> u8 {
    u8::MAX - ((alpha << 1) + (alpha >> 6))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the average of bytes, and `as` stops at the largest byte"
)]
fn channel(value: f64, largest: u8) -> u8 {
    ((value + 0.5) as u8).min(largest)
}

fn average(image: &RgbaImage, columns: &Below, rows: &Below) -> Rgba<u8> {
    let mut colours = [0.0; 3];
    let (mut alpha, mut opaque, mut all) = (0.0, 0.0, 0.0);
    for (row, high) in rows {
        for (column, wide) in columns {
            let part = wide * high;
            // GD gives black for a pixel outside of the image.
            let pixel = image.get_pixel_checked(*column, *row);
            let Rgba([red, green, blue, own]) = pixel.copied().unwrap_or(Rgba([0, 0, 0, 255]));
            let own = to_gd(own);
            let factor = f64::from(TRANSPARENT - own) * part;
            for (sum, value) in colours.iter_mut().zip([red, green, blue]) {
                *sum += f64::from(value) * factor;
            }
            alpha += f64::from(own) * part;
            opaque += factor;
            all += part;
        }
    }
    if opaque <= 0.0 || all <= 0.0 {
        return NOTHING;
    }
    let alpha = channel(alpha / all, TRANSPARENT);
    if alpha == TRANSPARENT {
        return NOTHING;
    }
    let mean = opaque / all;
    let [red, green, blue] = colours.map(|sum| channel(sum / all / mean, u8::MAX));
    Rgba([red, green, blue, from_gd(alpha)])
}

/// The copy of an image.
pub fn run(image: &RgbaImage, step: &Step) -> RgbaImage {
    let Area { x, y, size } = step.target;
    let source = step.source;
    let columns = portions(size.width, source.x, source.size.width);
    let rows = portions(size.height, source.y, source.size.height);
    let place = |start: i64, position: u32| u32::try_from(i64::from(position) - start).ok();
    RgbaImage::from_fn(step.canvas.width, step.canvas.height, |column, row| {
        let columns = place(x, column).and_then(|column| columns.get(column as usize));
        let rows = place(y, row).and_then(|row| rows.get(row as usize));
        match (columns, rows) {
            (Some(columns), Some(rows)) => average(image, columns, rows),
            _ => NOTHING,
        }
    })
}
