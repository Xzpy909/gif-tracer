//! Turns the pixels of a frame into color numbers, and compresses them.

use crate::area::Area;
use crate::histogram::Histogram;
use crate::lzw_encoder::{compress, OPTIONAL};
use crate::palette::{choose_colors, NearestColor};
use crate::Dithering;

pub const MAX_COLORS: usize = 256;

/// The color table that all frames can use. It grows as long as there is room.
#[derive(Default)]
pub struct SharedColors {
    pub colors: Vec<[u8; 3]>,
    pub transparent: Option<u8>,
}

/// What a frame does with a pixel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pixel {
    /// Nothing, so that what is under it stays.
    Skip,
    /// It gets this color.
    Draw([u8; 3]),
}

/// The colors and compressed pixels of a frame.
pub struct FrameData {
    /// The colors, if the frame has its own.
    pub own_colors: Option<Vec<[u8; 3]>>,
    pub transparent: Option<u8>,
    /// The code size and the sub-blocks.
    pub data: Vec<u8>,
}

/// Compresses the pixels in `area`.
///
/// `pixel_at` gives the pixel at a position on the canvas, and `shown_at` the color that is there
/// already. `on_draw` gets the position and the color of each pixel that the frame changes.
pub fn encode_frame(
    area: Area,
    canvas_width: usize,
    pixel_at: impl Fn(usize) -> Pixel,
    shown_at: impl Fn(usize) -> Option<[u8; 3]>,
    mut on_draw: impl FnMut(usize, [u8; 3]),
    shared: &mut SharedColors,
    dithering: Dithering,
) -> FrameData {
    let positions = || area.rows(canvas_width).flatten();
    let histogram = Histogram::of_pixels(positions().filter_map(|at| match pixel_at(at) {
        Pixel::Draw(color) => Some(color),
        Pixel::Skip => None,
    }));
    let has_skipped = positions().any(|at| pixel_at(at) == Pixel::Skip);
    // Transparency helps to compress frames that are over others. Without it, some programs don't
    // clear a frame either.
    let prefers_transparent =
        has_skipped || shared.transparent.is_some() || positions().any(|at| shown_at(at).is_some());

    let mut colors = histogram.colors();
    let room = MAX_COLORS - usize::from(has_skipped);
    let is_exact = histogram.exact_count().is_some_and(|count| count <= room);
    drop(histogram);
    let mut palette: Vec<[u8; 3]> = if is_exact {
        colors.iter().map(|c| c.color).collect()
    } else {
        choose_colors(&mut colors, MAX_COLORS - usize::from(prefers_transparent))
    };
    drop(colors);

    let wants_transparent = has_skipped || (prefers_transparent && palette.len() < MAX_COLORS);
    let is_shared = shared.add(&palette, wants_transparent);
    let transparent = if is_shared {
        shared.transparent.filter(|_| wants_transparent)
    } else if wants_transparent {
        palette.push([0; 3]);
        Some((palette.len() - 1) as u8)
    } else {
        None
    };
    let (table, excluded) = if is_shared {
        (&shared.colors, shared.transparent)
    } else {
        (&palette, transparent)
    };

    let mut numbers = Vec::with_capacity(area.width * area.height);
    let mut nearest = NearestColor::new(table, excluded);
    let mut diffusion =
        (!is_exact && dithering == Dithering::Diffusion).then(|| Diffusion::new(area.width));
    for (y, row) in area.rows(canvas_width).enumerate() {
        let start = numbers.len();
        numbers.resize(start + area.width, u16::from(transparent.unwrap_or(0)));
        let numbers = &mut numbers[start..];
        // Every other row goes from right to left, to avoid visible lines.
        let is_backward = diffusion.is_some() && y % 2 == 1;
        for i in 0..area.width {
            let x = if is_backward { area.width - 1 - i } else { i };
            let at = row.start + x;
            let shown = shown_at(at);
            let number = match pixel_at(at) {
                Pixel::Skip => {
                    let Some(shown) = shown else {
                        continue;
                    };
                    // The frame could also draw the color that is there.
                    let number = nearest.find(shown);
                    if table[usize::from(number)] != shown {
                        continue;
                    }
                    number
                }
                Pixel::Draw(color) => {
                    let number = match &mut diffusion {
                        Some(diffusion) => {
                            let wanted = diffusion.adjust(x, color);
                            let number = nearest.find(wanted);
                            diffusion.spread(x, is_backward, wanted, table[usize::from(number)]);
                            number
                        }
                        None => nearest.find(color),
                    };
                    on_draw(at, table[usize::from(number)]);
                    number
                }
            };
            let is_optional = transparent.is_some() && shown == Some(table[usize::from(number)]);
            numbers[x] = u16::from(number) | if is_optional { OPTIONAL } else { 0 };
        }
        if let Some(diffusion) = &mut diffusion {
            diffusion.next_row();
        }
    }
    let data = compress(&numbers, transparent);
    FrameData {
        own_colors: (!is_shared).then_some(palette),
        transparent,
        data,
    }
}

impl SharedColors {
    /// Adds the colors that are missing. Changes nothing and returns false if they don't fit.
    fn add(&mut self, colors: &[[u8; 3]], with_transparent: bool) -> bool {
        let is_known = |color: &[u8; 3]| {
            let mut known = self.colors.iter().enumerate();
            known.any(|(i, c)| c == color && self.transparent != Some(i as u8))
        };
        let missing: Vec<[u8; 3]> = colors.iter().filter(|c| !is_known(c)).copied().collect();
        let adds_transparent = with_transparent && self.transparent.is_none();
        if self.colors.len() + missing.len() + usize::from(adds_transparent) > MAX_COLORS {
            return false;
        }
        self.colors.extend(missing);
        if adds_transparent {
            self.transparent = Some(self.colors.len() as u8);
            self.colors.push([0; 3]);
        }
        true
    }
}

/// Floyd-Steinberg error diffusion: what a pixel is off by is made up for by its neighbors.
struct Diffusion {
    /// Sixteen times the errors for this row and the next one, with one more pixel at both ends.
    this_row: Vec<[i32; 3]>,
    next_row: Vec<[i32; 3]>,
}

impl Diffusion {
    fn new(width: usize) -> Self {
        Diffusion {
            this_row: vec![[0; 3]; width + 2],
            next_row: vec![[0; 3]; width + 2],
        }
    }

    fn adjust(&self, x: usize, color: [u8; 3]) -> [u8; 3] {
        let errors = self.this_row[x + 1];
        std::array::from_fn(|i| (i32::from(color[i]) + ((errors[i] + 8) >> 4)).clamp(0, 255) as u8)
    }

    fn spread(&mut self, x: usize, is_backward: bool, wanted: [u8; 3], got: [u8; 3]) {
        let at = x + 1;
        let (ahead, behind) = if is_backward {
            (at - 1, at + 1)
        } else {
            (at + 1, at - 1)
        };
        for i in 0..3 {
            let error = i32::from(wanted[i]) - i32::from(got[i]);
            self.this_row[ahead][i] += error * 7;
            self.next_row[behind][i] += error * 3;
            self.next_row[at][i] += error * 5;
            self.next_row[ahead][i] += error;
        }
    }

    fn next_row(&mut self) {
        std::mem::swap(&mut self.this_row, &mut self.next_row);
        self.next_row.fill([0; 3]);
    }
}
