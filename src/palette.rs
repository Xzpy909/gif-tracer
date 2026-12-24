//! Chooses the colors of a frame, and finds the nearest one for a pixel.

use crate::histogram::WeightedColor;

/// How often the chosen colors are improved.
const ROUNDS: usize = 2;

/// Weighted sums of some colors.
#[derive(Clone, Copy, Default)]
struct Sums {
    weight: f64,
    channels: [f64; 3],
}

impl Sums {
    fn add(&mut self, other: &Sums) {
        self.weight += other.weight;
        for (sum, other) in self.channels.iter_mut().zip(other.channels) {
            *sum += other;
        }
    }

    fn without(&self, other: &Sums) -> Sums {
        let mut rest = *self;
        rest.weight -= other.weight;
        for (sum, other) in rest.channels.iter_mut().zip(other.channels) {
            *sum -= other;
        }
        rest
    }

    /// Grows with how much of the squared error one average color for all of them removes.
    fn score(&self) -> f64 {
        self.channels.iter().map(|c| c * c).sum::<f64>() / self.weight
    }

    fn average(&self) -> [u8; 3] {
        self.channels.map(|c| (c / self.weight).round() as u8)
    }
}

impl From<&WeightedColor> for Sums {
    fn from(color: &WeightedColor) -> Self {
        let weight = f64::from(color.weight);
        Sums {
            weight,
            channels: color.color.map(|c| f64::from(c) * weight),
        }
    }
}

/// Where to cut a group of colors in two.
#[derive(Clone, Copy)]
struct Cut {
    channel: usize,
    /// The first value of the channel in the second half.
    value: u8,
    /// How much less the squared error is afterwards.
    gain: f64,
}

fn best_cut(colors: &[WeightedColor]) -> Option<Cut> {
    if colors.len() < 2 {
        return None;
    }
    let mut by_value = [[Sums::default(); 256]; 3];
    let mut total = Sums::default();
    for color in colors {
        let sums = Sums::from(color);
        total.add(&sums);
        for (by_value, value) in by_value.iter_mut().zip(color.color) {
            by_value[usize::from(value)].add(&sums);
        }
    }
    let mut best: Option<Cut> = None;
    for (channel, by_value) in by_value.iter().enumerate() {
        let mut below = Sums::default();
        for (value, sums) in by_value.iter().enumerate() {
            let above = total.without(&below);
            if sums.weight > 0.0 && below.weight > 0.0 && above.weight > 0.0 {
                let gain = below.score() + above.score() - total.score();
                if gain > best.map_or(-1.0, |best| best.gain) {
                    best = Some(Cut {
                        channel,
                        value: value as u8,
                        gain,
                    });
                }
            }
            below.add(sums);
        }
    }
    best
}

/// Chooses up to `count` colors that are close to all the given ones.
pub fn choose_colors(colors: &mut [WeightedColor], count: usize) -> Vec<[u8; 3]> {
    // Cut the group where it helps the most until there are enough of them.
    let mut groups = vec![(0..colors.len(), best_cut(colors))];
    while groups.len() < count {
        let gain = |i: &usize| groups[*i].1.map_or(-1.0, |cut| cut.gain);
        let widest = (0..groups.len()).max_by(|a, b| gain(a).total_cmp(&gain(b)));
        let Some((i, cut)) = widest.and_then(|i| Some((i, groups[i].1?))) else {
            break;
        };
        let range = groups[i].0.clone();
        let group = &mut colors[range.clone()];
        let mut middle = 0;
        for j in 0..group.len() {
            if group[j].color[cut.channel] < cut.value {
                group.swap(j, middle);
                middle += 1;
            }
        }
        let middle = range.start + middle;
        for (at, half) in [(i, range.start..middle), (groups.len(), middle..range.end)] {
            let entry = (half.clone(), best_cut(&colors[half]));
            if at < groups.len() {
                groups[at] = entry;
            } else {
                groups.push(entry);
            }
        }
    }
    let average = |colors: &[WeightedColor]| {
        let mut sums = Sums::default();
        colors.iter().for_each(|c| sums.add(&c.into()));
        sums.average()
    };
    let mut chosen: Vec<[u8; 3]> = groups
        .iter()
        .map(|(range, _)| average(&colors[range.clone()]))
        .collect();

    // Move each color to the average of those that are nearest to it (k-means).
    for _ in 0..ROUNDS {
        let mut sums = vec![Sums::default(); chosen.len()];
        let mut nearest = NearestColor::new(&chosen, None);
        for color in colors.iter() {
            sums[usize::from(nearest.find(color.color))].add(&color.into());
        }
        let better = sums.iter().filter(|sums| sums.weight > 0.0);
        chosen = better.map(Sums::average).collect();
    }
    chosen.sort_unstable();
    chosen.dedup();
    chosen
}

/// The colors are split into cubes with this many bits for each side.
const CUBE_BITS: u32 = 5;
const CUBE_SIDE: i32 = 1 << (8 - CUBE_BITS);

/// Finds the nearest color of a palette.
///
/// For each small cube of colors it remembers which ones can be the nearest there, so that only
/// a few have to be compared.
pub struct NearestColor<'a> {
    palette: &'a [[u8; 3]],
    excluded: Option<u8>,
    /// Where the candidates of each cube start, and how many there are. None are known at first.
    cubes: Vec<(u32, u16)>,
    candidates: Vec<u8>,
}

impl<'a> NearestColor<'a> {
    /// The palette has from 1 to 256 colors. The one with the number `excluded` is never found.
    pub fn new(palette: &'a [[u8; 3]], excluded: Option<u8>) -> Self {
        NearestColor {
            palette,
            excluded,
            cubes: vec![(0, 0); 1 << (3 * CUBE_BITS)],
            candidates: Vec::new(),
        }
    }

    #[inline]
    pub fn find(&mut self, color: [u8; 3]) -> u8 {
        let cube = color.iter().fold(0, |cube, &c| {
            cube << CUBE_BITS | usize::from(c >> (8 - CUBE_BITS))
        });
        if self.cubes[cube].1 == 0 {
            self.fill_cube(cube, color);
        }
        let (start, count) = self.cubes[cube];
        let start = start as usize;
        let mut best = (i32::MAX, 0);
        for &candidate in &self.candidates[start..start + usize::from(count)] {
            let other = self.palette[usize::from(candidate)];
            let distance = (0..3)
                .map(|i| (i32::from(color[i]) - i32::from(other[i])).pow(2))
                .sum();
            if distance < best.0 {
                best = (distance, candidate);
            }
        }
        best.1
    }

    /// Finds the colors that can be the nearest for something in the cube of `color`.
    fn fill_cube(&mut self, cube: usize, color: [u8; 3]) {
        let low = color.map(|c| i32::from(c) & -CUBE_SIDE);
        let mut closest = [0; 256];
        let mut limit = i32::MAX;
        for (i, (closest, other)) in closest.iter_mut().zip(self.palette).enumerate() {
            if Some(i as u8) == self.excluded {
                *closest = i32::MAX;
                continue;
            }
            let mut farthest = 0;
            for (low, &c) in low.iter().zip(other) {
                let c = i32::from(c);
                let high = low + CUBE_SIDE - 1;
                *closest += (c.clamp(*low, high) - c).pow(2);
                farthest += (c - low).abs().max((c - high).abs()).pow(2);
            }
            limit = limit.min(farthest);
        }
        let start = self.candidates.len();
        for (i, &closest) in closest[..self.palette.len()].iter().enumerate() {
            if closest <= limit && closest != i32::MAX {
                self.candidates.push(i as u8);
            }
        }
        let count = self.candidates.len() - start;
        self.cubes[cube] = (start as u32, count as u16);
    }
}

#[cfg(test)]
mod tests {
    use super::NearestColor;

    #[test]
    fn finds_the_nearest_color() {
        // The excluded color is black, and it is closer to dark colors than all the others.
        let palette: [[u8; 3]; 4] = [[250, 250, 250], [90, 80, 70], [0, 0, 0], [80, 90, 60]];
        let mut nearest = NearestColor::new(&palette, Some(2));
        for red in (0..=255).step_by(5) {
            for green in (0..=255).step_by(5) {
                for blue in (0..=255).step_by(5) {
                    let color: [u8; 3] = [red, green, blue];
                    let distance = |i: usize| -> u32 {
                        let pairs = color.iter().zip(palette[i]);
                        pairs.map(|(a, b)| u32::from(a.abs_diff(b)).pow(2)).sum()
                    };
                    let found = usize::from(nearest.find(color));
                    assert_ne!(found, 2);
                    let best = [0, 1, 3].map(distance).into_iter().min();
                    assert_eq!(Some(distance(found)), best, "{color:?}");
                }
            }
        }
    }
}
