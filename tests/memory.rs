//! Encoding must not take much memory. This test is on its own because it measures its process.

#![cfg(target_os = "linux")]

use gif_tracer::{decode, encode, AnimationEncoder, ColorType, Dithering};

/// The most memory that this process has had so far, in bytes.
fn peak_memory() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find_map(|l| l.strip_prefix("VmHWM:"));
    let kilobytes = line.unwrap().trim().trim_end_matches(" kB");
    kilobytes.parse::<u64>().unwrap() * 1024
}

#[test]
fn takes_little_memory() {
    // Noise is the worst case, because it has the most colors and does not compress.
    let (width, height) = (3000, 2000);
    let count = u64::from(width * height);
    let mut noise = 1u32;
    let mut pixels: Vec<u8> = (0..count * 4)
        .map(|_| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (noise >> 24) as u8
        })
        .collect();

    let before = peak_memory();
    let file = encode(
        &pixels,
        width,
        height,
        ColorType::Rgba8,
        Dithering::Diffusion,
    )
    .unwrap();
    let per_pixel = (peak_memory() - before) as f64 / count as f64;
    assert!(per_pixel < 7.0, "{per_pixel} bytes per pixel to encode");

    decode(&file).unwrap();
    let per_pixel = (peak_memory() - before) as f64 / count as f64;
    assert!(per_pixel < 10.0, "{per_pixel} bytes per pixel to decode");
    drop(file);

    // The number of frames only adds the size of the file.
    let mut encoder = AnimationEncoder::new(width, height, 0, Dithering::None).unwrap();
    for i in 0..6 {
        pixels[4 * i..4 * i + 400].fill(255);
        encoder.add_frame(&pixels, 50).unwrap();
    }
    encoder.finish().unwrap();
    let per_pixel = (peak_memory() - before) as f64 / count as f64;
    assert!(per_pixel < 16.0, "{per_pixel} bytes per pixel to animate");
}
