//! Pictures for the tests.

/// RGBA pixels made from a function of the position.
pub fn picture(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
    (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .flat_map(|(x, y)| pixel(x, y))
        .collect()
}

/// Leaves out the alpha channel.
pub fn without_alpha(rgba: &[u8]) -> Vec<u8> {
    let pixels = rgba.chunks_exact(4);
    pixels.flat_map(|p| [p[0], p[1], p[2]]).collect()
}

/// A picture with many colors that change slowly.
pub fn gradient(width: u32, height: u32) -> Vec<u8> {
    picture(width, height, |x, y| {
        let part = |a: u32, size: u32| (a * 255 / size) as u8;
        [
            part(x, width),
            part(y, height),
            part(x + y, width + height),
            255,
        ]
    })
}

/// Numbers that look random, but are the same every time.
pub struct Random(pub u32);

impl Random {
    pub fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((u64::from(self.0) * limit as u64) >> 32) as usize
    }
}
