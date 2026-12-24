//! Still images must come back as they were, or close to it if they have too many colors.

use crate::images::{gradient, picture, without_alpha, Random};
use gif_tracer::{decode, encode, ColorType, Dithering, EncodeError};

/// Encodes RGBA pixels and returns the size of the file and the RGBA pixels that come back.
fn round_trip(pixels: &[u8], width: u32, height: u32, dithering: Dithering) -> (usize, Vec<u8>) {
    let file = encode(pixels, width, height, ColorType::Rgba8, dithering).unwrap();
    let image = decode(&file).unwrap();
    assert_eq!((image.width, image.height), (width, height));
    let pixels = match image.color_type {
        ColorType::Rgba8 => image.pixels,
        ColorType::Rgb8 => {
            let pixels = image.pixels.chunks_exact(3);
            pixels.flat_map(|p| [p[0], p[1], p[2], 255]).collect()
        }
    };
    (file.len(), pixels)
}

#[test]
fn keeps_images_with_few_colors() {
    let mut random = Random(3);
    for count in [1, 2, 3, 4, 5, 16, 17, 100, 255, 256] {
        for with_alpha in [false, true] {
            if with_alpha && count == 256 {
                continue;
            }
            // Dark colors are close to the unused color of transparent pixels.
            let color = |i: usize| [(i / 9) as u8, (i % 9) as u8, (i * 7 % 256) as u8, 255];
            let pixels: Vec<u8> = (0..97 * 61)
                .flat_map(|i| {
                    if with_alpha && random.below(3) == 0 {
                        [0; 4]
                    } else if i < count {
                        color(i)
                    } else {
                        color(random.below(count))
                    }
                })
                .collect();
            let (_, decoded) = round_trip(&pixels, 97, 61, Dithering::Diffusion);
            assert!(decoded == pixels, "{count} colors, alpha: {with_alpha}");
        }
    }
}

#[test]
fn keeps_images_of_any_size() {
    for (width, height) in [(1, 1), (1, 300), (300, 1), (65535, 1), (1, 65535), (255, 2)] {
        let pixels = picture(width, height, |x, y| [(x / 7 + y / 5) as u8, 3, 9, 255]);
        let (_, decoded) = round_trip(&pixels, width, height, Dithering::None);
        assert!(decoded == pixels, "{width}x{height}");
    }
}

#[test]
fn keeps_images_that_fill_the_codes() {
    // Noise uses up the codes quickly. The flat part in the middle uses few of them.
    let mut random = Random(4);
    let pixels: Vec<u8> = (0..400 * 300)
        .flat_map(|i| {
            let is_flat = (40_000..90_000).contains(&i);
            let value = if is_flat { 7 } else { random.below(200) };
            [value as u8, 0, 0, 255]
        })
        .collect();
    let (_, decoded) = round_trip(&pixels, 400, 300, Dithering::None);
    assert!(decoded == pixels);
}

#[test]
fn makes_alpha_all_or_nothing() {
    let pixels = [9, 9, 9, 127, 8, 8, 8, 128, 0, 0, 0, 255, 1, 2, 3, 0];
    let (_, decoded) = round_trip(&pixels, 4, 1, Dithering::Diffusion);
    assert_eq!(
        decoded,
        [0, 0, 0, 0, 8, 8, 8, 255, 0, 0, 0, 255, 0, 0, 0, 0]
    );
    let (_, decoded) = round_trip(&[5; 40], 10, 1, Dithering::Diffusion);
    assert_eq!(decoded, [0; 40]);
}

/// The average squared error, after making the images softer by averaging squares of this size.
fn error(a: &[u8], b: &[u8], width: usize, square: usize) -> f64 {
    let height = a.len() / 4 / width;
    let mut sum = 0.0;
    let mut count = 0;
    for y in 0..=height - square {
        for x in 0..=width - square {
            for channel in 0..3 {
                let mut difference = 0;
                for i in 0..square * square {
                    let at = ((y + i / square) * width + x + i % square) * 4 + channel;
                    difference += i32::from(a[at]) - i32::from(b[at]);
                }
                sum += (f64::from(difference) / (square * square) as f64).powi(2);
                count += 1;
            }
        }
    }
    sum / f64::from(count)
}

#[test]
fn stays_close_to_images_with_many_colors() {
    let pixels = gradient(200, 150);
    let (plain_size, plain) = round_trip(&pixels, 200, 150, Dithering::None);
    let (dithered_size, dithered) = round_trip(&pixels, 200, 150, Dithering::Diffusion);
    let plain_error = error(&pixels, &plain, 200, 1);
    assert!(plain_error < 25.0, "{plain_error}");
    // From a distance, dithering is closer. It takes more space.
    let distant = [&plain, &dithered].map(|image| error(&pixels, image, 200, 4));
    assert!(distant[1] * 4.0 < distant[0], "{distant:?}");
    assert!(plain_size < dithered_size);
}

#[test]
fn takes_rgb_too() {
    let pixels = gradient(50, 40);
    let rgb = without_alpha(&pixels);
    let encode = |pixels: &[u8], color_type| {
        encode(pixels, 50, 40, color_type, Dithering::Diffusion).unwrap()
    };
    assert_eq!(
        encode(&rgb, ColorType::Rgb8),
        encode(&pixels, ColorType::Rgba8)
    );
}

#[test]
fn refuses_wrong_input() {
    let encode = |length, width, height| {
        let pixels = vec![0; length];
        encode(&pixels, width, height, ColorType::Rgb8, Dithering::None).unwrap_err()
    };
    let wrong_size = |width, height| EncodeError::InvalidDimensions { width, height };
    assert_eq!(encode(0, 0, 1), wrong_size(0, 1));
    assert_eq!(encode(3, 1, 65536), wrong_size(1, 65536));
    assert_eq!(
        encode(4, 1, 1),
        EncodeError::WrongBufferLength {
            expected: 3,
            actual: 4
        }
    );
}
