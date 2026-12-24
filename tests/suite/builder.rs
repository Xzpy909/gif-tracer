//! Writes GIF files piece by piece, also ones that the encoder never makes.
//!
//! The pixels are not really compressed. This is simple enough to be sure that it is right.

pub const RED: [u8; 4] = [255, 0, 0, 255];
pub const GREEN: [u8; 4] = [0, 255, 0, 255];
pub const BLUE: [u8; 4] = [0, 0, 255, 255];
pub const WHITE: [u8; 4] = [255, 255, 255, 255];
pub const CLEAR: [u8; 4] = [0; 4];

/// Red, green, blue and white.
pub const COLORS: [u8; 12] = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];

/// A header with [`COLORS`] for all frames.
pub fn header(width: u16, height: u16) -> Vec<u8> {
    let mut out = b"GIF89a".to_vec();
    out.extend(width.to_le_bytes());
    out.extend(height.to_le_bytes());
    out.extend([0x81, 0, 0]);
    out.extend(COLORS);
    out
}

pub fn control(disposal: u8, delay: u16, transparent: Option<u8>) -> Vec<u8> {
    let [low, high] = delay.to_le_bytes();
    let flags = disposal << 2 | u8::from(transparent.is_some());
    vec![0x21, 0xf9, 4, flags, low, high, transparent.unwrap_or(0), 0]
}

/// The start of an image without its own colors: position, size and flags.
pub fn descriptor(area: [u16; 4], flags: u8) -> Vec<u8> {
    let mut out = vec![0x2c];
    out.extend(area.iter().flat_map(|n| n.to_le_bytes()));
    out.push(flags);
    out
}

/// Packs codes, given with their number of bits, into bytes.
pub fn pack(codes: impl IntoIterator<Item = (u32, u32)>) -> Vec<u8> {
    let mut bits = Vec::new();
    for (code, count) in codes {
        bits.extend((0..count).map(|i| (code >> i & 1) as u8));
    }
    let bytes = bits.chunks(8);
    bytes
        .map(|b| b.iter().rev().fold(0, |byte, bit| byte << 1 | bit))
        .collect()
}

/// Splits data into sub-blocks of this length.
pub fn sub_blocks(data: &[u8], length: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for block in data.chunks(length) {
        out.push(block.len() as u8);
        out.extend(block);
    }
    out.push(0);
    out
}

/// Stores numbers from 0 to 3, starting over so often that all codes have three bits.
pub fn pixels(numbers: &[u8]) -> Vec<u8> {
    let codes = numbers
        .chunks(2)
        .flat_map(|two| std::iter::once(4).chain(two.iter().map(|&n| u32::from(n))));
    let data = pack(codes.chain([5]).map(|code| (code, 3)));
    let mut out = vec![2];
    out.extend(sub_blocks(&data, 7));
    out
}

pub fn image(area: [u16; 4], numbers: &[u8]) -> Vec<u8> {
    [descriptor(area, 0), pixels(numbers)].concat()
}

pub const TRAILER: [u8; 1] = [0x3b];
