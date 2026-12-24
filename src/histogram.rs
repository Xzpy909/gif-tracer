//! Counts the colors of an image.

/// The most colors that are kept apart. With more, similar ones are counted together.
const MAX_COLORS: usize = 1 << 15;
const FIRST_SLOTS: usize = 1 << 9;

/// A color, or a group of similar ones.
#[derive(Clone, Copy, Default)]
struct Slot {
    /// The highest bits of the color.
    key: u32,
    /// How many pixels there are. Zero means that the slot is free.
    count: u32,
    /// The sum of the pixels, by channel.
    sums: [u64; 3],
}

/// A color that stands for a number of pixels.
#[derive(Clone, Copy)]
pub struct WeightedColor {
    pub color: [u8; 3],
    pub weight: f32,
}

pub struct Histogram {
    /// A hash table whose length is a power of two.
    slots: Vec<Slot>,
    used: usize,
    /// How many of the lowest bits of each channel are ignored to tell colors apart.
    ignored_bits: u32,
}

impl Histogram {
    pub fn new() -> Self {
        Histogram {
            slots: vec![Slot::default(); FIRST_SLOTS],
            used: 0,
            ignored_bits: 0,
        }
    }

    pub fn of_pixels(pixels: impl Iterator<Item = [u8; 3]>) -> Self {
        let mut histogram = Self::new();
        // Neighbors are often equal.
        let mut run: Option<([u8; 3], u32)> = None;
        for pixel in pixels {
            match &mut run {
                Some((color, count)) if *color == pixel => *count += 1,
                _ => {
                    if let Some((color, count)) = run {
                        histogram.add(color, count);
                    }
                    run = Some((pixel, 1));
                }
            }
        }
        if let Some((color, count)) = run {
            histogram.add(color, count);
        }
        histogram
    }

    fn add(&mut self, color: [u8; 3], count: u32) {
        self.add_slot(Slot {
            key: u32::from_be_bytes([0, color[0], color[1], color[2]]),
            count,
            sums: color.map(|c| u64::from(c) * u64::from(count)),
        });
    }

    /// Adds pixels, given a key with all or more of its bits.
    fn add_slot(&mut self, new: Slot) {
        let mask = 0x01_01_01 * (0xff >> self.ignored_bits << self.ignored_bits);
        let key = new.key & mask;
        let last = self.slots.len() - 1;
        let mut at = (key.wrapping_mul(0x9e37_79b1) >> 12) as usize & last;
        loop {
            let slot = &mut self.slots[at];
            if slot.count == 0 {
                *slot = Slot { key, ..new };
                self.used += 1;
                break;
            }
            if slot.key == key {
                slot.count += new.count;
                for (sum, new) in slot.sums.iter_mut().zip(new.sums) {
                    *sum += new;
                }
                return;
            }
            at = (at + 1) & last;
        }
        if self.used > MAX_COLORS {
            self.ignored_bits += 1;
            self.rebuild(self.slots.len());
        } else if self.used * 2 > self.slots.len() {
            self.rebuild(self.slots.len() * 2);
        }
    }

    fn rebuild(&mut self, length: usize) {
        let old = std::mem::replace(&mut self.slots, vec![Slot::default(); length]);
        self.used = 0;
        for slot in old {
            if slot.count > 0 {
                self.add_slot(slot);
            }
        }
    }

    /// The number of different colors, if there are no more than 256.
    pub fn exact_count(&self) -> Option<usize> {
        (self.ignored_bits == 0 && self.used <= 256).then_some(self.used)
    }

    pub fn colors(&self) -> Vec<WeightedColor> {
        let used = self.slots.iter().filter(|slot| slot.count > 0);
        used.map(|slot| {
            let count = u64::from(slot.count);
            WeightedColor {
                color: slot.sums.map(|sum| ((sum + count / 2) / count) as u8),
                weight: slot.count as f32,
            }
        })
        .collect()
    }
}
