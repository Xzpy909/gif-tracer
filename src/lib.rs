//! A GIF encoder and decoder in pure Rust, with no dependencies and no unsafe code.
//!
//! ```
//! use gif_tracer::{decode, encode, ColorType, Dithering};
//!
//! // Two pixels: one red, one transparent.
//! let pixels = [255, 0, 0, 255, 0, 0, 0, 0];
//! let gif = encode(&pixels, 2, 1, ColorType::Rgba8, Dithering::None)?;
//!
//! let image = decode(&gif)?;
//! assert_eq!((image.width, image.height), (2, 1));
//! assert_eq!(image.pixels, pixels);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [`Animation`] reads all the frames of a file, and [`AnimationEncoder`] makes animations.

mod animation;
mod animation_encoder;
mod area;
mod blocks;
mod frame_encoder;
mod histogram;
mod lzw_decoder;
mod lzw_encoder;
mod palette;

pub use animation::{Animation, Frame, Frames};
pub use animation_encoder::AnimationEncoder;

use std::fmt;

/// The largest width or height a GIF image can have.
pub const MAX_DIMENSION: u32 = (1 << 16) - 1;

/// How the bytes of the pixels are laid out. Rows follow each other without padding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorType {
    /// Three bytes per pixel: red, green, blue.
    Rgb8,
    /// Four bytes per pixel: red, green, blue, alpha (not premultiplied).
    Rgba8,
}

impl ColorType {
    /// The number of bytes one pixel takes.
    pub const fn bytes_per_pixel(self) -> usize {
        match self {
            ColorType::Rgb8 => 3,
            ColorType::Rgba8 => 4,
        }
    }
}

/// What to do about colors that are missing when an image has too many for a GIF.
///
/// This changes nothing for images with few enough colors, which are always kept exactly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dithering {
    /// Take the nearest color. This makes smaller files, but smooth areas can show bands.
    None,
    /// Mix the colors that there are in a fine pattern (Floyd-Steinberg error diffusion).
    #[default]
    Diffusion,
}

/// Why an image could not be encoded.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EncodeError {
    /// The width or height is zero or larger than [`MAX_DIMENSION`].
    InvalidDimensions {
        /// The width that was given.
        width: u32,
        /// The height that was given.
        height: u32,
    },
    /// The pixel buffer does not have the length that the dimensions call for.
    WrongBufferLength {
        /// The length that was needed, in bytes.
        expected: usize,
        /// The length that was given, in bytes.
        actual: usize,
    },
    /// A frame is shown for too long. The limit is 655,350 milliseconds.
    InvalidDuration,
    /// An animation needs at least one frame.
    NoFrames,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EncodeError::InvalidDimensions { width, height } => write!(
                f,
                "invalid image size {width}x{height}: each side must be from 1 to {MAX_DIMENSION}"
            ),
            EncodeError::WrongBufferLength { expected, actual } => {
                write!(f, "expected {expected} bytes of pixels, got {actual}")
            }
            EncodeError::InvalidDuration => write!(f, "a frame is shown for too long"),
            EncodeError::NoFrames => write!(f, "the animation has no frames"),
        }
    }
}

impl std::error::Error for EncodeError {}

/// Encodes an image as a complete GIF file with one frame.
///
/// A GIF has up to 256 colors, one of which can be transparent. An image that has no more than
/// that is kept exactly. For others, the best colors are chosen and the rest are replaced as
/// `dithering` says. Pixels with an alpha below 128 become transparent and all others opaque.
pub fn encode(
    pixels: &[u8],
    width: u32,
    height: u32,
    color_type: ColorType,
    dithering: Dithering,
) -> Result<Vec<u8>, EncodeError> {
    check_size(width, height)?;
    check_length(pixels, width, height, color_type)?;
    Ok(animation_encoder::encode_still(
        pixels, width, height, color_type, dithering,
    ))
}

fn check_size(width: u32, height: u32) -> Result<(), EncodeError> {
    let valid = 1..=MAX_DIMENSION;
    if !valid.contains(&width) || !valid.contains(&height) {
        return Err(EncodeError::InvalidDimensions { width, height });
    }
    Ok(())
}

/// Checks the pixels of an image whose size is valid.
fn check_length(
    pixels: &[u8],
    width: u32,
    height: u32,
    color_type: ColorType,
) -> Result<(), EncodeError> {
    let expected = (width as usize * height as usize).saturating_mul(color_type.bytes_per_pixel());
    if pixels.len() != expected {
        return Err(EncodeError::WrongBufferLength {
            expected,
            actual: pixels.len(),
        });
    }
    Ok(())
}

/// What a GIF file says about its image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info {
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// Whether there is more than one frame. [`Animation`] decodes them all.
    pub is_animated: bool,
}

/// A decoded image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// The width in pixels.
    pub width: u32,
    /// The height in pixels.
    pub height: u32,
    /// `Rgba8` if any pixel is transparent, otherwise `Rgb8`.
    pub color_type: ColorType,
    /// The pixels, row by row, without padding.
    pub pixels: Vec<u8>,
}

/// Why a file could not be decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DecodeError {
    /// The data does not start like a GIF file.
    NotGif,
    /// The data ends too early.
    Truncated,
    /// The file breaks a rule of the format.
    Invalid(&'static str),
    /// There is not enough memory for an image of this size.
    OutOfMemory,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DecodeError::NotGif => write!(f, "not a GIF file"),
            DecodeError::Truncated => write!(f, "the file ends too early"),
            DecodeError::Invalid(reason) => write!(f, "damaged GIF file: {reason}"),
            DecodeError::OutOfMemory => write!(f, "not enough memory for the image"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// Reads the size of an image without decoding it.
///
/// The start of the file is enough for the size. `is_animated` is only certain if `file` is the
/// whole file.
///
/// A small file can hold an image of up to 65535x65535 pixels, which takes more than 17 GB to
/// decode. Check the size first if the file comes from someone you don't trust.
pub fn read_info(file: &[u8]) -> Result<Info, DecodeError> {
    animation::read_info(file)
}

/// Decodes a GIF image. For an animation, this is the first frame.
///
/// Damage in later frames does not matter. See [`read_info`] for a way to refuse images that are
/// too large.
pub fn decode(file: &[u8]) -> Result<Image, DecodeError> {
    animation::decode_first(file)
}
