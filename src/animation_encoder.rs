//! Puts files together, and finds out what changes between the frames.

use crate::area::Area;
use crate::frame_encoder::{encode_frame, FrameData, Pixel, SharedColors};
use crate::{check_length, check_size, ColorType, Dithering, EncodeError};

/// The longest time that a frame can be shown for, in milliseconds.
const MAX_DURATION: u32 = u16::MAX as u32 * 10;
/// Browsers show frames that are shorter than this, in milliseconds, for much longer.
const MIN_RELIABLE_DURATION: u32 = 15;
/// The shortest delay that browsers keep to, in hundredths of a second.
const MIN_RELIABLE_DELAY: u64 = 2;

/// Pixels with less alpha than this become transparent.
const MIN_OPAQUE_ALPHA: u8 = 128;

// What the alpha channel of a waiting frame says.
const TRANSPARENT: u8 = 0;
/// The pixel is the same as in the frame before, and still on the canvas.
const UNCHANGED: u8 = 1;
const OPAQUE: u8 = 255;

const EMPTY_AREA: Area = Area {
    left: 0,
    top: 0,
    width: 1,
    height: 1,
};

struct EncodedFrame {
    area: Area,
    duration: u32,
    /// Whether the area becomes transparent before the next frame.
    is_cleared: bool,
    data: FrameData,
}

pub fn encode_still(
    pixels: &[u8],
    width: u32,
    height: u32,
    color_type: ColorType,
    dithering: Dithering,
) -> Vec<u8> {
    let area = Area {
        left: 0,
        top: 0,
        width: width as usize,
        height: height as usize,
    };
    let bytes = color_type.bytes_per_pixel();
    let pixel_at = |at: usize| {
        let pixel = &pixels[at * bytes..(at + 1) * bytes];
        if bytes == 4 && pixel[3] < MIN_OPAQUE_ALPHA {
            Pixel::Skip
        } else {
            Pixel::Draw([pixel[0], pixel[1], pixel[2]])
        }
    };
    let mut shared = SharedColors::default();
    let data = encode_frame(
        area,
        area.width,
        pixel_at,
        |_| None,
        |_, _| {},
        &mut shared,
        dithering,
    );
    let mut out = Vec::with_capacity(data.data.len() + 1024);
    write_header(&mut out, width, height, &shared);
    let frame = EncodedFrame {
        area,
        duration: 0,
        is_cleared: false,
        data,
    };
    if frame.data.transparent.is_some() {
        write_control(&mut out, &frame, 0);
    }
    write_image(&mut out, &frame);
    out.push(0x3b);
    out
}

/// Makes an animated GIF file from whole frames. Only what changes between them is stored.
///
/// Every frame can have its own colors. If up to 255 different ones change from one frame to the
/// next, they are kept exactly.
///
/// ```
/// use gif_tracer::{AnimationEncoder, Dithering};
///
/// let mut encoder = AnimationEncoder::new(2, 1, 0, Dithering::Diffusion)?;
/// encoder.add_frame(&[255, 0, 0, 255, 0, 0, 0, 0], 100)?;
/// encoder.add_frame(&[0, 0, 0, 0, 255, 0, 0, 255], 100)?;
/// let file = encoder.finish()?;
/// # Ok::<(), gif_tracer::EncodeError>(())
/// ```
pub struct AnimationEncoder {
    width: u32,
    height: u32,
    loop_count: u16,
    dithering: Dithering,
    shared: SharedColors,
    frames: Vec<EncodedFrame>,
    /// The RGBA pixels that a viewer shows before the waiting frame is drawn.
    canvas: Vec<u8>,
    /// The last frame, which is encoded when it is known what comes after it.
    waiting: Option<WaitingFrame>,
}

struct WaitingFrame {
    /// RGBA pixels, with one of the three values above as alpha.
    pixels: Vec<u8>,
    duration: u32,
}

impl AnimationEncoder {
    /// Starts an animation that plays `loop_count` times, or forever if that is zero.
    pub fn new(
        width: u32,
        height: u32,
        loop_count: u16,
        dithering: Dithering,
    ) -> Result<Self, EncodeError> {
        check_size(width, height)?;
        Ok(AnimationEncoder {
            width,
            height,
            loop_count,
            dithering,
            shared: SharedColors::default(),
            frames: Vec::new(),
            canvas: Vec::new(),
            waiting: None,
        })
    }

    /// Adds a frame of RGBA pixels that is shown for `duration` milliseconds.
    ///
    /// GIF files store hundredths of a second. The rounding evens out over the frames, so that
    /// the whole animation keeps its length. Pixels with an alpha below 128 become transparent
    /// and all others opaque.
    pub fn add_frame(&mut self, pixels: &[u8], duration: u32) -> Result<(), EncodeError> {
        check_length(pixels, self.width, self.height, ColorType::Rgba8)?;
        if duration > MAX_DURATION {
            return Err(EncodeError::InvalidDuration);
        }
        let Some(last) = &mut self.waiting else {
            let mut pixels = pixels.to_vec();
            for pixel in pixels.chunks_exact_mut(4) {
                pixel[3] = simple_alpha(pixel[3]);
            }
            self.canvas = vec![0; pixels.len()];
            self.waiting = Some(WaitingFrame { pixels, duration });
            return Ok(());
        };

        let is_opaque = |pixel: &[u8]| pixel[3] >= MIN_OPAQUE_ALPHA;
        let is_same = |old: &[u8], new: &[u8]| {
            if is_opaque(new) {
                old[3] != TRANSPARENT && old[..3] == new[..3]
            } else {
                old[3] == TRANSPARENT
            }
        };
        let is_reliable = last.duration.min(duration) >= MIN_RELIABLE_DURATION;
        if is_reliable && last.duration + duration <= MAX_DURATION {
            let mut pairs = last.pixels.chunks_exact(4).zip(pixels.chunks_exact(4));
            if pairs.all(|(old, new)| is_same(old, new)) {
                last.duration += duration;
                return Ok(());
            }
        }

        // Pixels can only become transparent again if the frame before clears its area.
        let old = &last.pixels;
        let (width, height) = (self.width as usize, self.height as usize);
        let erased = Area::around(width, height, |at| {
            old[4 * at + 3] != TRANSPARENT && !is_opaque(&pixels[4 * at..4 * at + 4])
        });
        self.encode_waiting(erased);
        if let Some(waiting) = &mut self.waiting {
            let shown = self.canvas.chunks_exact(4);
            let old_and_new = waiting
                .pixels
                .chunks_exact_mut(4)
                .zip(pixels.chunks_exact(4));
            for ((old, new), shown) in old_and_new.zip(shown) {
                let alpha = if is_opaque(new) && is_same(old, new) && shown[3] == OPAQUE {
                    UNCHANGED
                } else {
                    simple_alpha(new[3])
                };
                old.copy_from_slice(&[new[0], new[1], new[2], alpha]);
            }
            waiting.duration = duration;
        }
        Ok(())
    }

    /// Encodes the waiting frame, and updates the canvas to what is there before the next one.
    ///
    /// If there is an area to clear, the frame gets large enough to do that.
    fn encode_waiting(&mut self, cleared: Option<Area>) {
        let Some(WaitingFrame { pixels, duration }) = &self.waiting else {
            return;
        };
        let (width, height) = (self.width as usize, self.height as usize);
        // Some programs fill what the first frame leaves out, so let it cover everything.
        let is_first = self.frames.is_empty();
        let changed = Area::around(width, height, |at| is_first || pixels[4 * at + 3] == OPAQUE);
        let area = match (changed, cleared) {
            (Some(changed), Some(cleared)) => changed.union(cleared),
            (changed, cleared) => changed.or(cleared).unwrap_or(EMPTY_AREA),
        };
        let pixel_at = |at: usize| match pixels[4 * at + 3] {
            OPAQUE => Pixel::Draw([pixels[4 * at], pixels[4 * at + 1], pixels[4 * at + 2]]),
            _ => Pixel::Skip,
        };
        let canvas = std::cell::RefCell::new(&mut self.canvas);
        let data = encode_frame(
            area,
            width,
            pixel_at,
            |at| {
                let canvas = canvas.borrow();
                (canvas[4 * at + 3] == OPAQUE)
                    .then(|| [canvas[4 * at], canvas[4 * at + 1], canvas[4 * at + 2]])
            },
            |at, [r, g, b]| {
                canvas.borrow_mut()[4 * at..4 * at + 4].copy_from_slice(&[r, g, b, OPAQUE]);
            },
            &mut self.shared,
            self.dithering,
        );
        if cleared.is_some() {
            for row in area.rows(width) {
                self.canvas[row.start * 4..row.end * 4].fill(0);
            }
        }
        self.frames.push(EncodedFrame {
            area,
            duration: *duration,
            is_cleared: cleared.is_some(),
            data,
        });
    }

    /// Puts the file together. Fails if no frame was added.
    pub fn finish(mut self) -> Result<Vec<u8>, EncodeError> {
        if self.waiting.is_none() {
            return Err(EncodeError::NoFrames);
        }
        self.encode_waiting(None);
        let mut out = Vec::new();
        write_header(&mut out, self.width, self.height, &self.shared);
        if self.loop_count != 1 {
            // The file says how often to repeat it after the first time.
            let repeats = self.loop_count.saturating_sub(1);
            out.extend_from_slice(b"\x21\xff\x0bNETSCAPE2.0\x03\x01");
            out.extend_from_slice(&repeats.to_le_bytes());
            out.push(0);
        }
        let (mut wanted_time, mut time) = (0, 0);
        for frame in &self.frames {
            wanted_time += u64::from(frame.duration);
            let mut delay = ((wanted_time + 5) / 10).saturating_sub(time);
            if frame.duration >= MIN_RELIABLE_DURATION {
                delay = delay.max(MIN_RELIABLE_DELAY);
            }
            let delay = delay.min(u64::from(u16::MAX));
            time += delay;
            write_control(&mut out, frame, delay as u16);
            write_image(&mut out, frame);
        }
        out.push(0x3b);
        Ok(out)
    }
}

fn simple_alpha(alpha: u8) -> u8 {
    if alpha < MIN_OPAQUE_ALPHA {
        TRANSPARENT
    } else {
        OPAQUE
    }
}

/// The number of bits for the length of a color table, less one.
fn table_size(colors: &[[u8; 3]]) -> u8 {
    let bits = colors.len().next_power_of_two().trailing_zeros() as u8;
    bits.max(1) - 1
}

fn write_colors(out: &mut Vec<u8>, colors: &[[u8; 3]]) {
    let missing = (2 << table_size(colors)) - colors.len();
    out.extend(colors.iter().flatten());
    out.resize(out.len() + 3 * missing, 0);
}

fn write_number(out: &mut Vec<u8>, number: usize) {
    out.extend_from_slice(&(number as u16).to_le_bytes());
}

fn write_header(out: &mut Vec<u8>, width: u32, height: u32, shared: &SharedColors) {
    let colors = &shared.colors;
    out.extend_from_slice(b"GIF89a");
    write_number(out, width as usize);
    write_number(out, height as usize);
    // Eight bits per channel in the original image, then the background and the aspect ratio.
    // Some programs show the background color unless it is transparent.
    let table_flag = if colors.is_empty() { 0 } else { 0x80 };
    out.extend_from_slice(&[
        table_flag | 0x70 | table_size(colors),
        shared.transparent.unwrap_or(0),
        0,
    ]);
    if !colors.is_empty() {
        write_colors(out, colors);
    }
}

fn write_control(out: &mut Vec<u8>, frame: &EncodedFrame, delay: u16) {
    let disposal = if frame.is_cleared { 2 } else { 1 };
    let flags = disposal << 2 | u8::from(frame.data.transparent.is_some());
    out.extend_from_slice(&[0x21, 0xf9, 4, flags]);
    out.extend_from_slice(&delay.to_le_bytes());
    out.extend_from_slice(&[frame.data.transparent.unwrap_or(0), 0]);
}

fn write_image(out: &mut Vec<u8>, frame: &EncodedFrame) {
    out.push(0x2c);
    write_number(out, frame.area.left);
    write_number(out, frame.area.top);
    write_number(out, frame.area.width);
    write_number(out, frame.area.height);
    match &frame.data.own_colors {
        Some(colors) => {
            out.push(0x80 | table_size(colors));
            write_colors(out, colors);
        }
        None => out.push(0),
    }
    out.extend_from_slice(&frame.data.data);
}
