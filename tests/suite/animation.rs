//! Animations must play as they were given to the encoder.

use crate::images::{gradient, picture, Random};
use gif_tracer::{Animation, AnimationEncoder, Dithering, EncodeError, Frame};

pub fn encoded(width: u32, height: u32, frames: &[Vec<u8>], duration: u32) -> Vec<u8> {
    let mut encoder = AnimationEncoder::new(width, height, 0, Dithering::Diffusion).unwrap();
    for frame in frames {
        encoder.add_frame(frame, duration).unwrap();
    }
    encoder.finish().unwrap()
}

fn decoded(file: &[u8]) -> Vec<Frame> {
    let animation = Animation::open(file).unwrap();
    animation.frames().map(Result::unwrap).collect()
}

/// A square that moves over a background, which can be transparent.
pub fn moving_square(has_background: bool) -> Vec<Vec<u8>> {
    let frames = 0..8u32;
    frames
        .map(|i| {
            picture(75, 53, |x, y| {
                let (dx, dy) = (x.wrapping_sub(5 + 9 * i), y.wrapping_sub(3 + 4 * i));
                if dx < 20 && dy < 17 {
                    [220, (dx * 9) as u8, 40, 255]
                } else if has_background {
                    [(x / 9 * 20) as u8, (y / 9 * 20) as u8, 128, 255]
                } else {
                    [0; 4]
                }
            })
        })
        .collect()
}

#[test]
fn keeps_animations_with_few_colors() {
    for has_background in [true, false] {
        let frames = moving_square(has_background);
        let decoded = decoded(&encoded(75, 53, &frames, 40));
        assert_eq!(decoded.len(), frames.len());
        for (i, (decoded, frame)) in decoded.iter().zip(&frames).enumerate() {
            assert_eq!(decoded.duration, 40);
            assert!(&decoded.pixels == frame, "frame {i}, {has_background}");
        }
    }
}

#[test]
fn keeps_any_change() {
    // Pixels appear, change and disappear anywhere, in colors that are new all the time.
    let mut random = Random(5);
    for size in 1..12u32 {
        let mut frame = vec![0; (size * size * 4) as usize];
        let mut frames = Vec::new();
        for i in 0..60 {
            for _ in 0..random.below(1 + (size * size / 2) as usize) {
                let at = random.below((size * size) as usize) * 4;
                let pixel = if random.below(3) == 0 {
                    [0; 4]
                } else {
                    [random.below(3) as u8, i * 4, random.below(5) as u8, 255]
                };
                frame[at..at + 4].copy_from_slice(&pixel);
            }
            frames.push(frame.clone());
        }
        // Frames of zero length are never put together.
        let decoded = decoded(&encoded(size, size, &frames, 0));
        assert_eq!(decoded.len(), frames.len());
        for (i, (decoded, frame)) in decoded.iter().zip(&frames).enumerate() {
            assert!(&decoded.pixels == frame, "size {size}, frame {i}");
        }
    }
}

#[test]
fn does_not_touch_what_stays_the_same() {
    // A small square moves over an image with too many colors.
    let background = gradient(120, 90);
    let frames: Vec<Vec<u8>> = (0..4)
        .map(|i| {
            let mut frame = background.clone();
            for y in 10..20 {
                let start = (y * 120 + 10 + 5 * i) * 4;
                frame[start..start + 40].fill(255);
            }
            frame
        })
        .collect();
    let file = encoded(120, 90, &frames, 50);
    let still = encoded(120, 90, &frames[..1], 50);
    assert!(file.len() < still.len() + 3500, "{}", file.len());
    let decoded = decoded(&file);
    let below = 20 * 120 * 4;
    for frame in &decoded {
        assert!(frame.pixels[below..] == decoded[0].pixels[below..]);
    }
}

#[test]
fn shows_equal_frames_for_longer() {
    let (a, b) = (vec![255; 16], [[255; 12].as_slice(), &[0; 4]].concat());
    let mut encoder = AnimationEncoder::new(2, 2, 5, Dithering::None).unwrap();
    for (frame, duration) in [(&a, 30), (&a, 40), (&b, 20), (&b, 655_350), (&a, 20)] {
        encoder.add_frame(frame, duration).unwrap();
    }
    let file = encoder.finish().unwrap();
    assert_eq!(Animation::open(&file).unwrap().loop_count(), 5);
    let decoded: Vec<_> = decoded(&file)
        .into_iter()
        .map(|frame| (frame.pixels, frame.duration))
        .collect();
    let expected = [(a.clone(), 70), (b.clone(), 20), (b, 655_350), (a, 20)];
    assert_eq!(decoded, expected);
}

#[test]
fn keeps_the_length_of_the_animation() {
    let durations = |duration: u32, count: usize| -> Vec<u32> {
        let frames: Vec<Vec<u8>> = (0..count).map(|i| vec![i as u8 % 2 * 255; 4]).collect();
        let frames: Vec<Vec<u8>> = frames.iter().map(|f| vec![f[0], f[1], f[2], 255]).collect();
        let decoded = decoded(&encoded(1, 1, &frames, duration));
        decoded.iter().map(|frame| frame.duration).collect()
    };
    assert_eq!(durations(33, 6), [30, 40, 30, 30, 40, 30]);
    // Browsers would show frames of 10 ms for 100 ms.
    assert_eq!(durations(17, 7), [20; 7]);
    assert_eq!(durations(10, 3), [10; 3]);
    assert_eq!(durations(0, 3), [0; 3]);
}

#[test]
fn keeps_how_often_to_play() {
    for loop_count in [0, 1, 2, 65535] {
        let mut encoder = AnimationEncoder::new(1, 1, loop_count, Dithering::None).unwrap();
        encoder.add_frame(&[0; 4], 20).unwrap();
        let file = encoder.finish().unwrap();
        assert_eq!(Animation::open(&file).unwrap().loop_count(), loop_count);
    }
}

#[test]
fn refuses_wrong_input() {
    let new = |width, height| AnimationEncoder::new(width, height, 0, Dithering::None);
    assert!(matches!(
        new(65536, 1),
        Err(EncodeError::InvalidDimensions { .. })
    ));
    assert_eq!(new(1, 1).unwrap().finish(), Err(EncodeError::NoFrames));
    let mut encoder = new(1, 1).unwrap();
    assert_eq!(
        encoder.add_frame(&[0; 4], 655_351),
        Err(EncodeError::InvalidDuration)
    );
    assert!(matches!(
        encoder.add_frame(&[0; 3], 10),
        Err(EncodeError::WrongBufferLength { .. })
    ));
}
