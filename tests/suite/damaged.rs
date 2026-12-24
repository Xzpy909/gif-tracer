//! Damaged files must give an error or some picture, but never a panic. Overflows panic in tests.

use crate::builder;
use crate::images::{gradient, picture, Random};
use gif_tracer::{decode, read_info, Animation, AnimationEncoder, DecodeError, Dithering};

/// Reads a file in every way.
fn read(file: &[u8]) {
    let Ok(info) = read_info(file) else {
        assert!(decode(file).is_err());
        assert!(Animation::open(file).is_err());
        return;
    };
    // Damage in the header can ask for gigabytes, which is right but slow.
    if info.width * info.height > 1 << 20 {
        return;
    }
    if let Ok(image) = decode(file) {
        assert_eq!((image.width, image.height), (info.width, info.height));
        let bytes = image.color_type.bytes_per_pixel();
        let count = (info.width * info.height) as usize;
        assert_eq!(image.pixels.len(), count * bytes);
    }
    if let Ok(animation) = Animation::open(file) {
        assert!(animation.frames().count() <= animation.frame_count() + 1);
    }
}

fn samples() -> Vec<Vec<u8>> {
    let mut encoder = AnimationEncoder::new(40, 30, 2, Dithering::Diffusion).unwrap();
    encoder.add_frame(&gradient(40, 30), 50).unwrap();
    for i in 0..3 {
        let frame = picture(40, 30, |x, y| {
            let is_inside = (x + 40 - 9 * i) % 40 < 12 && y / 8 == i;
            [
                x as u8,
                9 * i as u8,
                y as u8,
                if is_inside { 255 } else { 0 },
            ]
        });
        encoder.add_frame(&frame, 50).unwrap();
    }
    let by_hand = [
        builder::header(4, 3),
        builder::control(3, 4, Some(1)),
        builder::image([1, 1, 4, 3], &[0, 1, 2, 3, 3, 2, 1, 0, 0, 1, 2, 3]),
        builder::control(2, 4, None),
        builder::descriptor([0, 0, 2, 9], 0x40),
        builder::pixels(&[2; 18]),
        b"\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\0".to_vec(),
        b"\x21\x01\x02hi\0".to_vec(),
        builder::image([3, 2, 1, 1], &[0]),
    ];
    vec![encoder.finish().unwrap(), by_hand.concat()]
}

#[test]
fn files_that_end_early() {
    for file in samples() {
        for length in 0..file.len() {
            read(&file[..length]);
        }
    }
}

#[test]
fn files_with_changed_bytes() {
    let mut random = Random(1);
    for file in samples() {
        for at in 0..file.len() {
            for value in [0, 1, 0x7f, 0x80, 0xff] {
                let mut file = file.clone();
                file[at] = value;
                read(&file);
            }
        }
        for _ in 0..20_000 {
            let mut file = file.clone();
            for _ in 0..=random.below(8) {
                let at = random.below(file.len());
                file[at] = random.below(256) as u8;
            }
            read(&file);
        }
    }
}

#[test]
fn random_bytes_as_pixels() {
    let mut random = Random(2);
    for i in 0..20_000 {
        let mut file = builder::header(50, 20);
        file.extend(builder::descriptor([0, 0, 50, 20], 0));
        file.push((i % 13) as u8);
        let length = random.below(300);
        file.extend((0..length).map(|_| random.below(256) as u8));
        read(&file);
    }
}

#[test]
fn a_small_file_with_the_largest_size() {
    // The pixels are wrong, which must be found out before getting memory for all of them.
    let max = u16::MAX;
    let mut file = builder::header(max, max);
    file.extend(builder::descriptor([max, max, max, max], 0));
    file.extend([2, 1, 0b111, 0]);
    let info = read_info(&file).unwrap();
    assert_eq!((info.width, info.height), (65535, 65535));
    assert_eq!(
        decode(&file),
        Err(DecodeError::Invalid("a wrong code in the pixels"))
    );
}
