//! Rectangles on the canvas.

use std::ops::Range;

/// A part of the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
}

impl Area {
    /// The part of the area that is on a canvas of this size.
    pub fn clip(self, canvas_width: usize, canvas_height: usize) -> Area {
        let left = self.left.min(canvas_width);
        let top = self.top.min(canvas_height);
        Area {
            left,
            top,
            width: self.width.min(canvas_width - left),
            height: self.height.min(canvas_height - top),
        }
    }

    /// The smallest area that contains both.
    pub fn union(self, other: Area) -> Area {
        let left = self.left.min(other.left);
        let top = self.top.min(other.top);
        let right = (self.left + self.width).max(other.left + other.width);
        let bottom = (self.top + self.height).max(other.top + other.height);
        Area {
            left,
            top,
            width: right - left,
            height: bottom - top,
        }
    }

    /// The pixels of each row of the area, counted from the start of the canvas.
    pub fn rows(self, canvas_width: usize) -> impl Iterator<Item = Range<usize>> {
        (self.top..self.top + self.height).map(move |y| {
            let start = y * canvas_width + self.left;
            start..start + self.width
        })
    }

    /// The smallest area with all the pixels for which `is_inside` is true, given their position
    /// from the start of the canvas.
    pub fn around(
        canvas_width: usize,
        canvas_height: usize,
        is_inside: impl Fn(usize) -> bool,
    ) -> Option<Area> {
        let (mut left, mut right) = (canvas_width, 0);
        let (mut top, mut bottom) = (canvas_height, 0);
        for y in 0..canvas_height {
            let row = y * canvas_width;
            let Some(first) = (0..canvas_width).find(|x| is_inside(row + x)) else {
                continue;
            };
            let last = (first..canvas_width).rfind(|x| is_inside(row + x));
            left = left.min(first);
            right = right.max(last.unwrap_or(first) + 1);
            top = top.min(y);
            bottom = y + 1;
        }
        (bottom > 0).then(|| Area {
            left,
            top,
            width: right - left,
            height: bottom - top,
        })
    }
}
