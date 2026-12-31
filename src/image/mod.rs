//! What Bolt uses of `league/glide` and `intervention/image`: smaller copies
//! of images. The pixels are those of the GD library of PHP. The files are not
//! the same, because the crates that write them are not those libraries.

use std::io::Cursor;
use std::num::NonZeroU32;

use image::codecs::gif::{GifDecoder, GifEncoder, Repeat};
use image::metadata::LoopCount;
use image::{AnimationDecoder, Delay, Frame, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use image_webp::{EncoderParams, WebPEncoder};
use jpeg_encoder::{PixelDensity, SamplingFactor};
use ravif::Img;

pub mod resample;
pub mod shape;

use shape::{Size, steps};

/// The largest image that the server reads or makes, in pixels. PHP has a
/// limit too: the memory of a request.
pub const MAX_PIXELS: u64 = 50_000_000;
/// The bytes of one pixel.
const PIXEL_BYTES: u64 = 4;
/// The dots per inch that GD writes in a file.
const DENSITY: u16 = 96;
/// The speed of the AVIF encoder, from 1 to 10. GD takes 6 by default.
const AVIF_SPEED: u8 = 6;

/// Why there is no copy of an image.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file is not an image that Bolt can read.
    #[error("Failed to decode unsupported image format from binary data")]
    Decode(#[source] Option<Box<dyn std::error::Error + Send + Sync>>),
    /// The original or the copy has too many pixels.
    #[error("The image has more than {MAX_PIXELS} pixels")]
    TooLarge,
    /// The copy cannot become a file.
    #[error("Failed to encode image")]
    Encode(#[source] Box<dyn std::error::Error + Send + Sync>),
}

type Result<T> = std::result::Result<T, Error>;

fn decode_error(error: impl std::error::Error + Send + Sync + 'static) -> Error {
    Error::Decode(Some(Box::new(error)))
}

fn encode_error(error: impl std::error::Error + Send + Sync + 'static) -> Error {
    Error::Encode(Box::new(error))
}

/// An image file in the memory: one picture, or the pictures of an animation.
pub struct Picture {
    format: ImageFormat,
    frames: Vec<(RgbaImage, Delay)>,
    loops: LoopCount,
}

/// `getimagesize()`: whether an image is not too large to read.
fn check(size: (u32, u32)) -> Result<()> {
    if u64::from(size.0) * u64::from(size.1) > MAX_PIXELS {
        return Err(Error::TooLarge);
    }
    Ok(())
}

fn read_avif(bytes: &[u8]) -> Result<RgbaImage> {
    let options = heifer::Options::new().with_max_pixels(MAX_PIXELS);
    let image = heifer::decode_with_options(bytes, &options).map_err(decode_error)?;
    let pixels = image.to_rgba8();
    RgbaImage::from_raw(image.width, image.height, pixels).ok_or(Error::Decode(None))
}

impl Picture {
    /// `decodeBinary()`: reads a file. A photo is upright afterwards.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let format = image::guess_format(bytes).map_err(decode_error)?;
        let still = |image| Self {
            format,
            frames: vec![(image, Delay::from_numer_denom_ms(0, 1))],
            loops: LoopCount::Infinite,
        };
        match format {
            ImageFormat::Avif => return read_avif(bytes).map(still),
            ImageFormat::Gif => return Self::read_gif(bytes),
            _ => {}
        }
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(MAX_PIXELS * PIXEL_BYTES * 2);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(decode_error)?;
        check(decoder.dimensions())?;
        let orientation = decoder.orientation().ok();
        let mut image = image::DynamicImage::from_decoder(decoder).map_err(decode_error)?;
        // GD reads this only from a JPEG file.
        if let Some(orientation) = orientation.filter(|_| format == ImageFormat::Jpeg) {
            image.apply_orientation(orientation);
        }
        Ok(still(image.into_rgba8()))
    }

    fn read_gif(bytes: &[u8]) -> Result<Self> {
        let decoder = GifDecoder::new(Cursor::new(bytes)).map_err(decode_error)?;
        check(decoder.dimensions())?;
        let area = u64::from(decoder.dimensions().0) * u64::from(decoder.dimensions().1);
        let loops = decoder.loop_count();
        let mut frames = Vec::new();
        for frame in decoder.into_frames() {
            let frame = frame.map_err(decode_error)?;
            frames.push((frame.clone().into_buffer(), frame.delay()));
            if area * frames.len() as u64 > MAX_PIXELS {
                return Err(Error::TooLarge);
            }
        }
        if frames.is_empty() {
            return Err(Error::Decode(None));
        }
        Ok(Self {
            format: ImageFormat::Gif,
            frames,
            loops,
        })
    }

    /// The width and the height.
    pub fn size(&self) -> Size {
        let (width, height) = self
            .frames
            .first()
            .map_or((1, 1), |(image, _)| image.dimensions());
        Size { width, height }
    }

    /// The pictures.
    pub fn images(&self) -> impl Iterator<Item = &RgbaImage> {
        self.frames.iter().map(|(image, _)| image)
    }

    /// The manipulator `Size` of Glide: `fit` says what to do with an image
    /// of another form.
    pub fn resize(&mut self, width: i64, height: i64, fit: &str) -> Result<()> {
        for step in steps(self.size(), width, height, fit) {
            let copies = self.frames.len() as u64;
            let canvas = u64::from(step.canvas.width) * u64::from(step.canvas.height);
            if canvas.saturating_mul(copies) > MAX_PIXELS {
                return Err(Error::TooLarge);
            }
            for (image, _) in &mut self.frames {
                *image = resample::run(image, &step);
            }
        }
        Ok(())
    }

    /// `Encoder::run()`: a file in the format of the original. `quality` goes
    /// from 0 to 100.
    pub fn write(&self, quality: u8) -> Result<Vec<u8>> {
        let Some((image, _)) = self.frames.first() else {
            return Err(Error::Decode(None));
        };
        match self.format {
            ImageFormat::Gif => self.write_gif(),
            ImageFormat::Avif => write_avif(image, quality),
            ImageFormat::WebP => write_webp(image, quality),
            ImageFormat::Png => {
                let mut file = Cursor::new(Vec::new());
                image
                    .write_to(&mut file, ImageFormat::Png)
                    .map_err(encode_error)?;
                Ok(file.into_inner())
            }
            _ => write_jpeg(image, quality),
        }
    }

    fn write_gif(&self) -> Result<Vec<u8>> {
        let mut file = Vec::new();
        let mut encoder = GifEncoder::new(&mut file);
        if self.frames.len() > 1 {
            let repeat = match self.loops {
                LoopCount::Infinite => Repeat::Infinite,
                LoopCount::Finite(times) => {
                    Repeat::Finite(u16::try_from(NonZeroU32::get(times)).unwrap_or(u16::MAX))
                }
            };
            encoder.set_repeat(repeat).map_err(encode_error)?;
        }
        let frames = self.frames.iter();
        let frames = frames.map(|(image, delay)| Frame::from_parts(image.clone(), 0, 0, *delay));
        encoder.encode_frames(frames).map_err(encode_error)?;
        drop(encoder);
        Ok(file)
    }
}

/// The media type of the file with a copy, from its first bytes.
pub fn media_type(bytes: &[u8]) -> &'static str {
    image::guess_format(bytes).map_or("application/octet-stream", |format| format.to_mime_type())
}

/// The image on white: a JPEG file has no transparent pixels.
fn write_jpeg(image: &RgbaImage, quality: u8) -> Result<Vec<u8>> {
    let on_white = |colour: u8, alpha: u8| {
        let (colour, alpha) = (u16::from(colour), u16::from(alpha));
        let white = u16::from(u8::MAX);
        u8::try_from((colour * alpha + white * (white - alpha)) / white).unwrap_or(u8::MAX)
    };
    let pixels: Vec<u8> = image
        .pixels()
        .flat_map(|pixel| {
            let [red, green, blue, alpha] = pixel.0;
            [red, green, blue].map(|colour| on_white(colour, alpha))
        })
        .collect();
    let side = |length: u32| u16::try_from(length).map_err(encode_error);
    let (width, height) = (side(image.width())?, side(image.height())?);
    let mut file = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut file, quality.max(1));
    encoder.set_sampling_factor(SamplingFactor::R_4_2_0);
    encoder.set_density(PixelDensity::dpi(DENSITY));
    encoder
        .encode(&pixels, width, height, jpeg_encoder::ColorType::Rgb)
        .map_err(encode_error)?;
    Ok(file)
}

/// `QualityToCompression()` of libwebp: the crate takes the step of the
/// quantisation in place of the quality.
fn webp_quality(quality: u8) -> u8 {
    let quality = f64::from(quality.min(100)) / 100.0;
    let linear = if quality < 0.75 {
        quality * 2.0 / 3.0
    } else {
        2.0_f64.mul_add(quality, -1.0)
    };
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a number from 0 to 100"
    )]
    let step = (linear.cbrt() * 100.0).round() as u8;
    step
}

/// Quality 100 is a file without loss, as in `intervention/image`.
fn write_webp(image: &RgbaImage, quality: u8) -> Result<Vec<u8>> {
    let mut parameters = EncoderParams::default();
    parameters.use_lossy = quality < 100;
    parameters.lossy_quality = webp_quality(quality);
    let mut file = Vec::new();
    let mut encoder = WebPEncoder::new(&mut file);
    encoder.set_params(parameters);
    let (width, height) = image.dimensions();
    encoder
        .encode(image.as_raw(), width, height, image_webp::ColorType::Rgba8)
        .map_err(encode_error)?;
    Ok(file)
}

fn write_avif(image: &RgbaImage, quality: u8) -> Result<Vec<u8>> {
    let pixels: Vec<_> = image
        .pixels()
        .map(|pixel| {
            let [red, green, blue, alpha] = pixel.0;
            ravif::RGBA8::new(red, green, blue, alpha)
        })
        .collect();
    let encoder = ravif::Encoder::new()
        .with_quality(f32::from(quality.max(1)))
        .with_speed(AVIF_SPEED);
    let picture = Img::new(
        pixels.as_slice(),
        image.width() as usize,
        image.height() as usize,
    );
    let file = encoder.encode_rgba(picture).map_err(encode_error)?;
    Ok(file.avif_file)
}
