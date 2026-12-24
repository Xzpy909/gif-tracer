//! Decompresses the pixels of a frame.

use crate::DecodeError;

const MAX_CODE_BITS: u32 = 12;
const MAX_CODES: usize = 1 << MAX_CODE_BITS;
const WRONG_CODE: DecodeError = DecodeError::Invalid("a wrong code in the pixels");

/// Reads codes from data that is split into sub-blocks.
struct CodeReader<'a> {
    data: &'a [u8],
    /// How many bytes are left before the length of the next sub-block.
    left_in_block: usize,
    bits: u32,
    bit_count: u32,
}

impl CodeReader<'_> {
    fn next_byte(&mut self) -> Option<u8> {
        if self.left_in_block == 0 {
            let (&length, rest) = self.data.split_first()?;
            self.data = if length == 0 { &[] } else { rest };
            self.left_in_block = usize::from(length);
        }
        let (&byte, rest) = self.data.split_first()?;
        self.data = rest;
        self.left_in_block -= 1;
        Some(byte)
    }

    /// Reads a code of up to 12 bits, or `None` if there are not enough bits left.
    #[inline]
    fn read(&mut self, bit_count: u32) -> Option<usize> {
        while self.bit_count < bit_count {
            self.bits |= u32::from(self.next_byte()?) << self.bit_count;
            self.bit_count += 8;
        }
        let code = self.bits & ((1 << bit_count) - 1);
        self.bits >>= bit_count;
        self.bit_count -= bit_count;
        Some(code as usize)
    }
}

/// A piece of the output that a code stands for.
#[derive(Clone, Copy)]
struct Piece {
    start: usize,
    length: usize,
}

/// Decodes up to `pixel_count` color numbers. There are fewer if the data ends before that.
pub fn decompress(
    data: &[u8],
    min_code_size: u8,
    pixel_count: usize,
) -> Result<Vec<u8>, DecodeError> {
    // Some files have more than the eight bits that are needed for 256 colors.
    if !(1..MAX_CODE_BITS).contains(&u32::from(min_code_size)) {
        return Err(DecodeError::Invalid("a wrong code size"));
    }
    let clear = 1usize << min_code_size;
    let end = clear + 1;
    let first_free = clear + 2;
    let first_code_bits = u32::from(min_code_size) + 1;

    let mut reader = CodeReader {
        data,
        left_in_block: 0,
        bits: 0,
        bit_count: 0,
    };
    let mut out: Vec<u8> = Vec::new();
    // A damaged file can claim any size, so only get much memory once the pixels are there.
    let likely_length = pixel_count.min(data.len().saturating_mul(16));
    out.try_reserve_exact(likely_length)
        .map_err(|_| DecodeError::OutOfMemory)?;

    // Every new code stands for the piece of the code before, and one more pixel. That is right
    // behind the piece in the output, so there is no need to store the pixels again.
    let mut pieces = [Piece {
        start: 0,
        length: 0,
    }; MAX_CODES];
    let mut next_code = first_free;
    let mut code_bits = first_code_bits;
    let mut previous: Option<Piece> = None;
    while out.len() < pixel_count {
        let Some(code) = reader.read(code_bits) else {
            break;
        };
        if code == clear {
            next_code = first_free;
            code_bits = first_code_bits;
            previous = None;
            continue;
        }
        if code == end {
            break;
        }
        if let Some(previous) = previous {
            if next_code < MAX_CODES {
                pieces[next_code] = Piece {
                    start: previous.start,
                    length: previous.length + 1,
                };
                next_code += 1;
            }
        }
        let start = out.len();
        let mut length = 1;
        if code < clear {
            let number = u8::try_from(code).map_err(|_| WRONG_CODE)?;
            out.try_reserve(1).map_err(|_| DecodeError::OutOfMemory)?;
            out.push(number);
        } else if code < next_code {
            let piece = pieces[code];
            length = piece.length;
            out.try_reserve(length)
                .map_err(|_| DecodeError::OutOfMemory)?;
            let piece_end = piece.start + length;
            out.extend_from_within(piece.start..piece_end.min(start));
            if piece_end > start {
                // The newest code ends with the first pixel that it stands for itself.
                out.push(out[start]);
            }
        } else {
            return Err(WRONG_CODE);
        }
        if next_code >= 1 << code_bits && code_bits < MAX_CODE_BITS {
            code_bits += 1;
        }
        previous = Some(Piece { start, length });
    }
    out.truncate(pixel_count);
    Ok(out)
}
