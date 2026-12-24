//! Decodes frames and draws them on the canvas.

use crate::area::Area;
use crate::blocks::{Blocks, Disposal, StoredFrame};
use crate::lzw_decoder::decompress;
use crate::{ColorType, DecodeError, Image, Info};

/// A GIF file, ready to be decoded frame by frame. It can also be a still image, with one frame.
///
/// ```no_run
/// let file = std::fs::read("animation.gif")?;
/// let animation = gif_tracer::Animation::open(&file)?;
/// for frame in animation.frames() {
///     let frame = frame?;
///     println!("{} bytes for {} ms", frame.pixels.len(), frame.duration);
/// }
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct Animation<'a> {
    width: usize,
    height: usize,
    loop_count: u16,
    frames: Vec<StoredFrame<'a>>,
    /// What is wrong with the file after the last frame.
    damage: Option<DecodeError>,
}

/// A frame of an animation, with everything that is visible while it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// How long to show it, in milliseconds.
    ///
    /// This is what the file says. Browsers show frames of 10 ms or less for 100 ms instead,
    /// because many old files have such a duration by mistake.
    pub duration: u32,
    /// The RGBA pixels of the whole canvas, row by row. The alpha is 0 or 255.
    pub pixels: Vec<u8>,
}

impl<'a> Animation<'a> {
    /// Reads the structure of a file. The frames are not decoded yet.
    ///
    /// If the file is damaged after the first frame, [`frames`](Self::frames) still gives the
    /// frames before the damage, and then the error.
    pub fn open(file: &'a [u8]) -> Result<Self, DecodeError> {
        let mut blocks = Blocks::of_file(file)?;
        let first = blocks.next_frame()?.ok_or(NO_FRAMES)?;
        let (width, height) = canvas_size(&blocks, &first)?;
        let mut frames = vec![first];
        let damage = loop {
            match blocks.next_frame() {
                Ok(Some(frame)) => frames.push(frame),
                Ok(None) => break None,
                Err(error) => break Some(error),
            }
        };
        Ok(Animation {
            width,
            height,
            loop_count: match blocks.repeats {
                None => 1,
                Some(0) => 0,
                Some(repeats) => repeats.saturating_add(1),
            },
            frames,
            damage,
        })
    }

    /// The width of the canvas in pixels.
    pub fn width(&self) -> u32 {
        self.width as u32
    }

    /// The height of the canvas in pixels.
    pub fn height(&self) -> u32 {
        self.height as u32
    }

    /// How often to play the animation. Zero means forever.
    pub fn loop_count(&self) -> u16 {
        self.loop_count
    }

    /// The number of frames that were found, which is at least one.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Decodes the frames one after the other.
    pub fn frames(&self) -> Frames<'_> {
        Frames {
            animation: self,
            next: 0,
            canvas: Canvas::new(self.width, self.height),
        }
    }
}

const NO_FRAMES: DecodeError = DecodeError::Invalid("the file has no image");

/// The size of the canvas. Some files leave it out, so take that of the first frame then.
fn canvas_size(blocks: &Blocks, first: &StoredFrame) -> Result<(usize, usize), DecodeError> {
    if blocks.width > 0 && blocks.height > 0 {
        return Ok((blocks.width, blocks.height));
    }
    if first.area.width == 0 || first.area.height == 0 {
        return Err(DecodeError::Invalid("the image is empty"));
    }
    Ok((first.area.width, first.area.height))
}

pub fn read_info(file: &[u8]) -> Result<Info, DecodeError> {
    let mut blocks = Blocks::of_file(file)?;
    let (width, height, is_animated) = if blocks.width > 0 && blocks.height > 0 {
        let has_first = matches!(blocks.next_frame(), Ok(Some(_)));
        let has_second = has_first && matches!(blocks.next_frame(), Ok(Some(_)));
        (blocks.width, blocks.height, has_second)
    } else {
        let first = blocks.next_frame()?.ok_or(NO_FRAMES)?;
        let (width, height) = canvas_size(&blocks, &first)?;
        (width, height, matches!(blocks.next_frame(), Ok(Some(_))))
    };
    Ok(Info {
        width: width as u32,
        height: height as u32,
        is_animated,
    })
}

pub fn decode_first(file: &[u8]) -> Result<Image, DecodeError> {
    let mut blocks = Blocks::of_file(file)?;
    let first = blocks.next_frame()?.ok_or(NO_FRAMES)?;
    let (width, height) = canvas_size(&blocks, &first)?;
    let mut canvas = Canvas::new(width, height);
    canvas.draw(&first)?;
    let mut pixels = canvas.pixels;
    let is_opaque = pixels.chunks_exact(4).all(|p| p[3] == 255);
    if is_opaque {
        let count = width * height;
        for i in 0..count {
            pixels.copy_within(4 * i..4 * i + 3, 3 * i);
        }
        pixels.truncate(3 * count);
        pixels.shrink_to_fit();
    }
    Ok(Image {
        width: width as u32,
        height: height as u32,
        color_type: if is_opaque {
            ColorType::Rgb8
        } else {
            ColorType::Rgba8
        },
        pixels,
    })
}

/// An iterator over the decoded frames of an [`Animation`]. It ends after an error.
pub struct Frames<'a> {
    animation: &'a Animation<'a>,
    next: usize,
    canvas: Canvas,
}

impl Iterator for Frames<'_> {
    type Item = Result<Frame, DecodeError>;

    fn next(&mut self) -> Option<Self::Item> {
        let index = self.next;
        self.next = index.saturating_add(1);
        let Some(frame) = self.animation.frames.get(index) else {
            self.next = usize::MAX;
            let is_first_after = index == self.animation.frames.len();
            return self
                .animation
                .damage
                .clone()
                .filter(|_| is_first_after)
                .map(Err);
        };
        let result = self.canvas.draw(frame).and_then(|()| {
            Ok(Frame {
                duration: u32::from(frame.delay) * 10,
                pixels: self.canvas.copy()?,
            })
        });
        if result.is_err() {
            self.next = usize::MAX;
        }
        Some(result)
    }
}

/// The picture that the frames are drawn on, one over the other.
struct Canvas {
    width: usize,
    height: usize,
    /// RGBA pixels. Empty until the first frame is drawn.
    pixels: Vec<u8>,
    /// What to do before the next frame.
    disposal: Disposal,
    /// The area of the last frame.
    area: Area,
    /// What the area was before the last frame, if that has to come back.
    saved: Vec<u8>,
}

impl Canvas {
    fn new(width: usize, height: usize) -> Self {
        Canvas {
            width,
            height,
            pixels: Vec::new(),
            disposal: Disposal::Keep,
            area: Area {
                left: 0,
                top: 0,
                width: 0,
                height: 0,
            },
            saved: Vec::new(),
        }
    }

    fn draw(&mut self, frame: &StoredFrame) -> Result<(), DecodeError> {
        // Decode first, so that a damaged file does not make us allocate a canvas for nothing.
        let numbers = decode_numbers(frame)?;
        let colors = color_table(frame)?;
        if self.pixels.is_empty() {
            self.pixels = transparent_pixels(self.width, self.height)?;
        }
        self.dispose();
        self.disposal = frame.disposal;
        self.area = frame.area.clip(self.width, self.height);
        if frame.disposal == Disposal::Restore {
            self.save()?;
        }
        if self.area.width == 0 {
            return Ok(());
        }
        for (i, row) in numbers.chunks(frame.area.width).enumerate() {
            let y = if frame.is_interlaced {
                interlaced_row(i, frame.area.height)
            } else {
                i
            };
            if y >= self.area.height {
                continue;
            }
            let start = ((self.area.top + y) * self.width + self.area.left) * 4;
            let to = &mut self.pixels[start..start + self.area.width * 4];
            for (to, &number) in to.chunks_exact_mut(4).zip(row) {
                let color = colors[usize::from(number)];
                if color[3] != 0 {
                    to.copy_from_slice(&color);
                }
            }
        }
        Ok(())
    }

    /// Removes the last frame as it asked for.
    fn dispose(&mut self) {
        let rows = self.area.rows(self.width);
        match self.disposal {
            Disposal::Keep => {}
            Disposal::Clear => {
                for row in rows {
                    self.pixels[row.start * 4..row.end * 4].fill(0);
                }
            }
            Disposal::Restore => {
                let mut saved = self.saved.as_slice();
                for row in rows {
                    let (from, rest) = saved.split_at(row.len() * 4);
                    self.pixels[row.start * 4..row.end * 4].copy_from_slice(from);
                    saved = rest;
                }
            }
        }
    }

    fn save(&mut self) -> Result<(), DecodeError> {
        self.saved.clear();
        self.saved
            .try_reserve(self.area.width * self.area.height * 4)
            .map_err(|_| DecodeError::OutOfMemory)?;
        for row in self.area.rows(self.width) {
            self.saved
                .extend_from_slice(&self.pixels[row.start * 4..row.end * 4]);
        }
        Ok(())
    }

    fn copy(&self) -> Result<Vec<u8>, DecodeError> {
        let mut pixels = Vec::new();
        pixels
            .try_reserve_exact(self.pixels.len())
            .map_err(|_| DecodeError::OutOfMemory)?;
        pixels.extend_from_slice(&self.pixels);
        Ok(pixels)
    }
}

fn transparent_pixels(width: usize, height: usize) -> Result<Vec<u8>, DecodeError> {
    let length = (width * height)
        .checked_mul(4)
        .ok_or(DecodeError::OutOfMemory)?;
    let mut pixels = Vec::new();
    pixels
        .try_reserve_exact(length)
        .map_err(|_| DecodeError::OutOfMemory)?;
    pixels.resize(length, 0);
    Ok(pixels)
}

fn decode_numbers(frame: &StoredFrame) -> Result<Vec<u8>, DecodeError> {
    let count = frame.area.width * frame.area.height;
    if count == 0 {
        return Ok(Vec::new());
    }
    let numbers = decompress(frame.data, frame.min_code_size, count)?;
    // Some programs leave out pixels at the end, which then stay transparent.
    if numbers.len() < count && frame.is_truncated {
        return Err(DecodeError::Truncated);
    }
    Ok(numbers)
}

/// The RGBA color for every number that a pixel can have.
fn color_table(frame: &StoredFrame) -> Result<[[u8; 4]; 256], DecodeError> {
    let colors = frame
        .colors
        .ok_or(DecodeError::Invalid("a frame has no colors"))?;
    let mut table = [[0, 0, 0, 255]; 256];
    for (entry, color) in table.iter_mut().zip(colors.chunks_exact(3)) {
        entry[..3].copy_from_slice(color);
    }
    if let Some(transparent) = frame.transparent {
        table[usize::from(transparent)] = [0; 4];
    }
    Ok(table)
}

/// Where the row that is stored at position `i` goes in an interlaced frame.
fn interlaced_row(mut i: usize, height: usize) -> usize {
    for (start, step) in [(0, 8), (4, 8), (2, 4)] {
        let count = height.saturating_sub(start).div_ceil(step);
        if i < count {
            return start + i * step;
        }
        i -= count;
    }
    1 + i * 2
}
