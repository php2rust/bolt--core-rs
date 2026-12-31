//! Port of `Manipulators/Size.php` of `league/glide` and of the sizes of
//! `intervention/image`: which part of an image goes where in its copy.

use std::sync::LazyLock;

use regex::Regex;

/// A width and a height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    /// The number of columns.
    pub width: u32,
    /// The number of rows.
    pub height: u32,
}

/// The place of a part of an image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// The first column. It can be outside of the image.
    pub x: i64,
    /// The first row. It can be outside of the image.
    pub y: i64,
    /// The size of the part.
    pub size: Size,
}

/// How to make a copy: the part `source` of the image becomes the part
/// `target` of a transparent image with the size `canvas`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// The size of the copy.
    pub canvas: Size,
    /// The part of the original.
    pub source: Area,
    /// The part of the copy.
    pub target: Area,
}

/// The part of an image to keep, in percent, and how much larger it becomes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Focus {
    x: i64,
    y: i64,
    zoom: f64,
}

const CENTRE: Focus = Focus {
    x: 50,
    y: 50,
    zoom: 1.0,
};

/// `getFit()`: how an image fits in a size of another form.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fit {
    Contain,
    Fill,
    FillMax,
    Max,
    Stretch,
    /// The part of the image that stays, as a position in thirds.
    Cover(Side, Side),
    Crop(Focus),
}

/// The start, the middle or the end of a direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Start,
    Middle,
    End,
}

static CROP: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(r"^crop-([0-9]{1,3})-([0-9]{1,3})(?:-([0-9]{1,3}(?:\.[0-9]+)?))*$").ok()
});

impl Size {
    /// A size that is not empty.
    const fn new(width: u32, height: u32) -> Self {
        Self {
            width: if width == 0 { 1 } else { width },
            height: if height == 0 { 1 } else { height },
        }
    }

    fn aspect_ratio(self) -> f64 {
        f64::from(self.width) / f64::from(self.height)
    }

    /// The width that belongs to a height.
    fn width_for(self, height: u32) -> u32 {
        rounded(f64::from(height) * self.aspect_ratio())
    }

    /// The height that belongs to a width.
    fn height_for(self, width: u32) -> u32 {
        rounded(f64::from(width) / self.aspect_ratio())
    }

    const fn fits_within(self, other: Self) -> bool {
        self.width <= other.width && self.height <= other.height
    }

    fn min(self, other: Self) -> Self {
        Self::new(self.width.min(other.width), self.height.min(other.height))
    }

    /// `scale()`: the largest size of the same form in `target`.
    fn scale(self, target: Self) -> Self {
        let own = Self::new(self.width_for(target.height), self.height_for(target.width));
        own.min(target)
    }

    /// `contain()`, which rounds in another way than `scale()`.
    fn contain(self, target: Self) -> Self {
        let by_width = Self::new(target.width, self.height_for(target.width));
        if by_width.fits_within(target) {
            return by_width;
        }
        Self::new(self.width_for(target.height), target.height)
    }

    /// `containDown()`: `contain()` that never makes an image larger.
    fn contain_down(self, target: Self) -> Self {
        let by_width = Self::new(target.width, self.height_for(target.width)).min(self);
        if by_width.fits_within(target) {
            return by_width;
        }
        Self::new(self.width_for(target.height), target.height).min(self)
    }

    /// The whole image.
    const fn all(self) -> Area {
        Area {
            x: 0,
            y: 0,
            size: self,
        }
    }

    /// `alignPivotTo()`: the place in an image of this size.
    fn place(self, size: Self, horizontal: Side, vertical: Side) -> Area {
        Area {
            x: offset(horizontal, self.width, size.width),
            y: offset(vertical, self.height, size.height),
            size,
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a size is a positive whole number, and `as` stops at the largest one"
)]
fn rounded(length: f64) -> u32 {
    (length.round() as u32).max(1)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a size is a positive whole number, and `as` stops at the largest one"
)]
const fn ceiled(length: f64) -> u32 {
    length.ceil() as u32
}

fn offset(side: Side, outer: u32, inner: u32) -> i64 {
    let half = |length: u32| i64::from(length.div_ceil(2));
    match side {
        Side::Start => 0,
        Side::Middle => half(outer) - half(inner),
        Side::End => i64::from(outer) - i64::from(inner),
    }
}

impl Fit {
    fn of_name(name: &str) -> Self {
        match name {
            "fill" => return Self::Fill,
            "fill-max" => return Self::FillMax,
            "max" => return Self::Max,
            "stretch" => return Self::Stretch,
            _ => {}
        }
        if let Some(position) = position(name) {
            return Self::Cover(position.0, position.1);
        }
        let Some(numbers) = CROP.as_ref().and_then(|crop| crop.captures(name)) else {
            return Self::Contain;
        };
        let percent = |index| {
            let number = numbers.get(index).map(|number| number.as_str().parse());
            number.and_then(Result::ok).filter(|number| *number <= 100)
        };
        let zoom = numbers
            .get(3)
            .map_or(Some(1.0), |zoom| zoom.as_str().parse::<f64>().ok())
            .filter(|zoom| *zoom > 0.0 && *zoom <= 100.0);
        Self::Crop(match (percent(1), percent(2), zoom) {
            (Some(x), Some(y), Some(zoom)) => Focus { x, y, zoom },
            _ => CENTRE,
        })
    }

    const fn zoom(self) -> f64 {
        match self {
            Self::Crop(focus) => focus.zoom,
            _ => 1.0,
        }
    }
}

/// The part of an image that `crop-top-left` and the like keep.
fn position(name: &str) -> Option<(Side, Side)> {
    let rest = name
        .strip_prefix("crop")
        .or_else(|| name.strip_prefix("cover"))?;
    Some(match rest {
        "" | "-center" => (Side::Middle, Side::Middle),
        "-top-left" => (Side::Start, Side::Start),
        "-top" => (Side::Middle, Side::Start),
        "-top-right" => (Side::End, Side::Start),
        "-left" => (Side::Start, Side::Middle),
        "-right" => (Side::End, Side::Middle),
        "-bottom-left" => (Side::Start, Side::End),
        "-bottom" => (Side::Middle, Side::End),
        "-bottom-right" => (Side::End, Side::End),
        _ => return None,
    })
}

/// `run()`: the steps that make the copy of an image. A width or a height that
/// is not positive follows from the other one.
pub fn steps(image: Size, width: i64, height: i64, fit: &str) -> Vec<Step> {
    let given = |length: i64| (length > 0).then(|| u32::try_from(length).unwrap_or(u32::MAX));
    let target = match (given(width), given(height)) {
        (None, None) => image,
        (Some(width), None) => Size::new(width, image.height_for(width)),
        (None, Some(height)) => Size::new(image.width_for(height), height),
        (Some(width), Some(height)) => Size::new(width, height),
    };
    let fit = Fit::of_name(fit);
    #[expect(clippy::float_cmp, reason = "1 is the value when there is no zoom")]
    if target == image && fit.zoom() == 1.0 {
        return Vec::new();
    }
    let resized = |size: Size| {
        vec![Step {
            canvas: size,
            source: image.all(),
            target: size.all(),
        }]
    };
    let padded = |size| {
        vec![Step {
            canvas: target,
            source: image.all(),
            target: target.place(size, Side::Middle, Side::Middle),
        }]
    };
    match fit {
        Fit::Contain => resized(image.scale(target)),
        Fit::Max => resized(image.scale(target).min(image)),
        Fit::Stretch => resized(target),
        Fit::Fill => padded(image.contain_down(target)),
        Fit::FillMax => padded(image.contain(target)),
        Fit::Cover(horizontal, vertical) => vec![Step {
            canvas: target,
            source: image.place(target.contain(image), horizontal, vertical),
            target: target.all(),
        }],
        Fit::Crop(focus) => crop(image, target, focus),
    }
}

/// `runCropResize()`.
fn crop(image: Size, target: Size, focus: Focus) -> Vec<Step> {
    let (width, height) = (f64::from(target.width), f64::from(target.height));
    let form = f64::from(image.height) / f64::from(image.width);
    let (wide, high) = if height > width * form {
        (height * image.aspect_ratio(), height)
    } else {
        (width, width * form)
    };
    let scaled = image.scale(Size::new(
        ceiled(wide * focus.zoom),
        ceiled(high * focus.zoom),
    ));
    let start = |outer: u32, inner: u32, percent: i64| {
        #[expect(clippy::cast_possible_truncation, reason = "PHP's `(int)`")]
        #[expect(clippy::cast_precision_loss, reason = "a percentage is small")]
        let place = (f64::from(outer) * percent as f64 / 100.0 - f64::from(inner) / 2.0) as i64;
        place.max(0).min(i64::from(outer) - i64::from(inner))
    };
    // The part of the image that is in the copy. The copy can be larger.
    let x = start(scaled.width, target.width, focus.x);
    let y = start(scaled.height, target.height, focus.y);
    let size = scaled.min(target);
    vec![
        Step {
            canvas: scaled,
            source: image.all(),
            target: scaled.all(),
        },
        Step {
            canvas: target,
            source: Area {
                x: x.max(0),
                y: y.max(0),
                size,
            },
            target: Area {
                x: (-x).max(0),
                y: (-y).max(0),
                size,
            },
        },
    ]
}
