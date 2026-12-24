//! Compresses the pixels of a frame.

const MAX_CODE_BITS: u32 = 12;
const MAX_CODES: u32 = 1 << MAX_CODE_BITS;
const TABLE_LENGTH: usize = 1 << 14;

/// Marks a pixel that can also be transparent, because the color is already there.
pub const OPTIONAL: u16 = 1 << 8;

/// Finds the code for a known code with one more pixel.
struct Codes {
    /// A hash table. Each entry has 20 bits for the key and 12 for the code. No code is zero.
    table: Vec<u32>,
}

impl Codes {
    /// The place of the entry, or the free one where it belongs.
    #[inline]
    fn find(&self, prefix: u32, number: u8) -> (usize, Option<u32>) {
        let key = prefix << 8 | u32::from(number);
        let mut at = (key.wrapping_mul(0x9e37_79b1) >> 18) as usize;
        loop {
            let entry = self.table[at];
            if entry == 0 {
                return (at, None);
            }
            if entry >> MAX_CODE_BITS == key {
                return (at, Some(entry % MAX_CODES));
            }
            at = (at + 1) % TABLE_LENGTH;
        }
    }
}

/// How many codes to look at together to see how well they fit.
const CHECK_INTERVAL: usize = 128;

/// Tells when to start over with new codes, once there is no room for more.
///
/// The old codes are kept for as long as they still do better than they did while being learned.
#[derive(Default)]
struct Progress {
    pixels: usize,
    codes: usize,
    /// The pixels and codes until there was no more room.
    learned: (usize, usize),
    /// The pixels and codes at the last check.
    checked: (usize, usize),
}

impl Progress {
    fn add_code(&mut self, is_learning: bool) {
        self.codes += 1;
        if is_learning {
            self.learned = (self.pixels, self.codes);
            self.checked = self.learned;
        }
    }

    fn is_outdated(&mut self) -> bool {
        if self.codes - self.checked.1 < CHECK_INTERVAL {
            return false;
        }
        let new_pixels = self.pixels - self.checked.0;
        self.checked = (self.pixels, self.codes);
        let (pixels, codes) = self.learned;
        new_pixels as u64 * (codes as u64) < pixels as u64 * CHECK_INTERVAL as u64
    }
}

/// Writes codes into sub-blocks.
struct CodeWriter {
    out: Vec<u8>,
    /// Where the length of the current sub-block goes.
    block_start: usize,
    bits: u32,
    bit_count: u32,
}

impl CodeWriter {
    fn write(&mut self, code: u32, bit_count: u32) {
        self.bits |= code << self.bit_count;
        self.bit_count += bit_count;
        while self.bit_count >= 8 {
            self.push(self.bits as u8);
            self.bits >>= 8;
            self.bit_count -= 8;
        }
    }

    fn push(&mut self, byte: u8) {
        if self.out.len() - self.block_start > 255 {
            self.out[self.block_start] = 255;
            self.block_start = self.out.len();
            self.out.push(0);
        }
        self.out.push(byte);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bit_count > 0 {
            self.push(self.bits as u8);
        }
        let last_length = self.out.len() - self.block_start - 1;
        self.out[self.block_start] = last_length as u8;
        if last_length > 0 {
            self.out.push(0);
        }
        self.out
    }
}

/// Compresses color numbers, some of which can have the [`OPTIONAL`] mark.
///
/// Returns the code size and all the sub-blocks, as they are stored in the file.
pub fn compress(pixels: &[u16], transparent: Option<u8>) -> Vec<u8> {
    let highest = pixels.iter().map(|&p| p as u8).max().unwrap_or(0);
    let highest = highest.max(transparent.unwrap_or(0));
    let min_code_size = (u8::BITS - highest.leading_zeros()).max(2);
    let clear = 1u32 << min_code_size;
    let end = clear + 1;

    let mut writer = CodeWriter {
        out: vec![min_code_size as u8, 0],
        block_start: 1,
        bits: 0,
        bit_count: 0,
    };
    let mut codes = Codes {
        table: vec![0; TABLE_LENGTH],
    };
    let mut next_code = clear + 2;
    let mut code_bits = min_code_size + 1;
    writer.write(clear, code_bits);

    // Transparency makes longer runs, so try that first where there is a choice.
    let preferred = |pixel: u16| match transparent {
        Some(transparent) if pixel & OPTIONAL != 0 => transparent,
        _ => pixel as u8,
    };
    let mut progress = Progress::default();
    let mut rest = pixels.iter().copied().peekable();
    while let Some(first) = rest.next() {
        progress.pixels += 1;
        // Take as many pixels as there is a code for.
        let mut code = u32::from(preferred(first));
        let mut free = None;
        while let Some(&pixel) = rest.peek() {
            let number = preferred(pixel);
            let (place, mut longer) = codes.find(code, number);
            free = Some((place, number));
            if longer.is_none() && number != pixel as u8 {
                longer = codes.find(code, pixel as u8).1;
            }
            match longer {
                Some(longer) => code = longer,
                None => break,
            }
            free = None;
            rest.next();
            progress.pixels += 1;
        }
        writer.write(code, code_bits);
        progress.add_code(next_code < MAX_CODES);
        if next_code == 1 << code_bits && code_bits < MAX_CODE_BITS {
            code_bits += 1;
        }
        let Some((place, number)) = free else {
            // That was the last pixel.
            break;
        };
        if next_code < MAX_CODES {
            codes.table[place] = (code << 8 | u32::from(number)) << MAX_CODE_BITS | next_code;
            next_code += 1;
        } else if progress.is_outdated() {
            writer.write(clear, code_bits);
            codes.table.fill(0);
            next_code = clear + 2;
            code_bits = min_code_size + 1;
            progress = Progress::default();
        }
    }
    writer.write(end, code_bits);
    writer.finish()
}
