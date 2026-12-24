//! Files that are made by hand, with pixels that are known.

use crate::builder::*;
use gif_tracer::{decode, read_info, Animation, ColorType, DecodeError};

/// The pixels and durations of all frames.
fn frames(file: &[u8]) -> Vec<(Vec<[u8; 4]>, u32)> {
    let animation = Animation::open(file).unwrap();
    let frames = animation.frames().map(Result::unwrap);
    frames
        .map(|frame| {
            let pixels = frame.pixels.chunks_exact(4);
            (
                pixels.map(|p| [p[0], p[1], p[2], p[3]]).collect(),
                frame.duration,
            )
        })
        .collect()
}

#[test]
fn reads_a_still_image() {
    let file = [
        header(3, 2),
        image([0, 0, 3, 2], &[0, 1, 2, 3, 0, 1]),
        TRAILER.to_vec(),
    ]
    .concat();
    let info = read_info(&file).unwrap();
    assert_eq!((info.width, info.height, info.is_animated), (3, 2, false));
    let image = decode(&file).unwrap();
    assert_eq!((image.width, image.height), (3, 2));
    assert_eq!(image.color_type, ColorType::Rgb8);
    let expected = [RED, GREEN, BLUE, WHITE, RED, GREEN].map(|[r, g, b, _]| [r, g, b]);
    assert_eq!(image.pixels, expected.concat());

    // Many files lack the trailer, and some have other data after it.
    assert_eq!(decode(&file[..file.len() - 1]), Ok(image.clone()));
    assert_eq!(decode(&[&file[..], b"more"].concat()), Ok(image));
}

#[test]
fn reads_codes_that_stand_for_themselves() {
    // Code 6 is used right after the code that defines it, and means "0 0".
    let data = pack([(4, 3), (0, 3), (6, 3), (7, 3), (5, 4)]);
    let file = [
        header(6, 1),
        descriptor([0, 0, 6, 1], 0),
        vec![2],
        sub_blocks(&data, 1),
    ]
    .concat();
    assert_eq!(frames(&file)[0].0, [RED; 6]);
}

#[test]
fn keeps_reading_when_there_is_no_room_for_more_codes() {
    // After 4096 codes, a file can go on with those that there are.
    let count = 6000;
    let mut next = 6;
    let mut bits = 3;
    let mut codes = vec![(4, 3)];
    for i in 0..count {
        codes.push((i % 4, bits));
        if i > 0 && next < 4096 {
            next += 1;
            if next == 1 << bits && bits < 12 {
                bits += 1;
            }
        }
    }
    codes.push((5, bits));
    let file = [
        header(count as u16, 1),
        descriptor([0, 0, count as u16, 1], 0),
        vec![2],
        sub_blocks(&pack(codes), 255),
    ]
    .concat();
    let colors = [RED, GREEN, BLUE, WHITE];
    let expected: Vec<_> = (0..count as usize).map(|i| colors[i % 4]).collect();
    assert_eq!(frames(&file)[0].0, expected);
}

#[test]
fn sorts_the_rows_of_interlaced_images() {
    for height in 1..=20u16 {
        let mut order: Vec<u16> = Vec::new();
        for (start, step) in [(0, 8), (4, 8), (2, 4), (1, 2)] {
            order.extend((start..height).step_by(step));
        }
        let numbers: Vec<u8> = order.iter().map(|y| (y * 7 % 4) as u8).collect();
        let file = [
            header(1, height),
            descriptor([0, 0, 1, height], 0x40),
            pixels(&numbers),
        ]
        .concat();
        let colors = [RED, GREEN, BLUE, WHITE];
        let expected: Vec<_> = (0..height)
            .map(|y| colors[usize::from(y * 7 % 4)])
            .collect();
        assert_eq!(frames(&file)[0].0, expected, "height {height}");
    }
}

#[test]
fn uses_the_colors_of_the_frame() {
    let mut own = descriptor([0, 0, 2, 1], 0x80);
    own.extend([10, 20, 30, 40, 50, 60]);
    let file = [
        header(2, 1),
        own,
        // Number 3 is not in the table, which makes it black.
        pixels(&[1, 3]),
        image([0, 0, 1, 1], &[1]),
    ]
    .concat();
    let black = [0, 0, 0, 255];
    let frames = frames(&file);
    assert_eq!(frames[0].0, [[40, 50, 60, 255], black]);
    assert_eq!(frames[1].0, [GREEN, black]);
}

#[test]
fn removes_frames_as_they_ask_for() {
    // A red row, then a green pixel that is removed in different ways, then a blue one.
    let play = |disposal: u8| {
        let file = [
            header(3, 1),
            control(1, 5, None),
            image([0, 0, 3, 1], &[0, 0, 0]),
            control(disposal, 0, None),
            image([1, 0, 1, 1], &[1]),
            control(0, 300, Some(3)),
            image([0, 0, 2, 1], &[2, 3]),
            TRAILER.to_vec(),
        ]
        .concat();
        assert!(read_info(&file).unwrap().is_animated);
        frames(&file)
    };
    for (disposal, middle) in [(0, GREEN), (1, GREEN), (2, CLEAR), (3, RED), (4, RED)] {
        assert_eq!(
            play(disposal),
            [
                (vec![RED; 3], 50),
                (vec![RED, GREEN, RED], 0),
                (vec![BLUE, middle, RED], 3000),
            ],
            "disposal {disposal}"
        );
    }
}

#[test]
fn cuts_off_what_is_outside_the_canvas() {
    let file = [
        header(2, 2),
        control(3, 0, None),
        image([1, 1, 3, 2], &[0, 1, 2, 3, 0, 1]),
        control(2, 0, None),
        image([5, 0, 1, 1], &[0]),
        control(2, 0, None),
        image([0, 1, 9, 9], &[1; 81]),
        image([0, 0, 0, 0], &[]),
    ]
    .concat();
    let frames: Vec<_> = frames(&file).into_iter().map(|f| f.0).collect();
    assert_eq!(frames[0], [CLEAR, CLEAR, CLEAR, RED]);
    assert_eq!(frames[1], [CLEAR; 4]);
    assert_eq!(frames[2], [CLEAR, CLEAR, GREEN, GREEN]);
    assert_eq!(frames[3], [CLEAR; 4]);
}

#[test]
fn takes_a_missing_size_from_the_first_frame() {
    let file = [header(0, 0), image([0, 0, 2, 1], &[0, 1])].concat();
    let info = read_info(&file).unwrap();
    assert_eq!((info.width, info.height), (2, 1));
    assert_eq!(frames(&file)[0].0, [RED, GREEN]);
}

#[test]
fn reads_how_often_to_play() {
    let with_extension = |extension: &[u8]| {
        let file = [
            header(1, 1),
            extension.to_vec(),
            image([0, 0, 1, 1], &[0]),
            TRAILER.to_vec(),
        ]
        .concat();
        Animation::open(&file).unwrap().loop_count()
    };
    assert_eq!(with_extension(b""), 1);
    assert_eq!(with_extension(b"\x21\xfe\x02hi\0"), 1);
    assert_eq!(with_extension(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\0"), 0);
    assert_eq!(
        with_extension(b"\x21\xff\x0bNETSCAPE2.0\x03\x01\x02\0\0"),
        3
    );
    assert_eq!(
        with_extension(b"\x21\xff\x0bANIMEXTS1.0\x03\x01\xff\xff\0"),
        65535
    );
    assert_eq!(
        with_extension(b"\x21\xff\x0bMOONFORGE.1\x03\x01\x02\0\0"),
        1
    );
}

#[test]
fn leaves_missing_pixels_transparent() {
    // The data ends properly, but too early.
    let file = [header(2, 2), image([0, 0, 2, 2], &[0, 1, 2])].concat();
    assert_eq!(frames(&file)[0].0, [RED, GREEN, BLUE, CLEAR]);
    assert_eq!(decode(&file).unwrap().color_type, ColorType::Rgba8);
}

#[test]
fn gives_the_frames_before_the_damage() {
    let good = [header(1, 1), image([0, 0, 1, 1], &[0])].concat();
    let second = image([0, 0, 1, 1], &[1]);
    let cases = [
        // Without its last bytes, the second frame has no pixels.
        (second[..second.len() - 3].to_vec(), DecodeError::Truncated),
        (second[..5].to_vec(), DecodeError::Truncated),
        (vec![7], DecodeError::Invalid("an unknown kind of block")),
        (
            [descriptor([0, 0, 1, 1], 0), vec![2, 1, 0b111, 0]].concat(),
            DecodeError::Invalid("a wrong code in the pixels"),
        ),
        (
            [descriptor([0, 0, 1, 1], 0), vec![12, 1, 0, 0]].concat(),
            DecodeError::Invalid("a wrong code size"),
        ),
    ];
    for (rest, error) in cases {
        let file = [good.clone(), rest].concat();
        assert!(decode(&file).is_ok());
        let animation = Animation::open(&file).unwrap();
        let mut frames = animation.frames();
        assert!(matches!(frames.next(), Some(Ok(_))));
        assert_eq!(frames.next(), Some(Err(error)));
        assert_eq!(frames.next(), None);
        assert_eq!(frames.next(), None);
    }
}

#[test]
fn refuses_files_without_an_image() {
    assert_eq!(decode(b"RIFF1234WEBP"), Err(DecodeError::NotGif));
    assert_eq!(decode(b""), Err(DecodeError::Truncated));
    assert_eq!(decode(b"GIF8"), Err(DecodeError::Truncated));
    let empty = [header(1, 1), TRAILER.to_vec()].concat();
    let no_image = DecodeError::Invalid("the file has no image");
    assert_eq!(decode(&empty), Err(no_image.clone()));
    assert_eq!(Animation::open(&empty).err(), Some(no_image));
    // The size is there all the same.
    assert_eq!(read_info(&empty).unwrap().width, 1);

    let mut no_colors = b"GIF87a\x01\0\x01\0\0\0\0".to_vec();
    no_colors.extend(image([0, 0, 1, 1], &[0]));
    assert_eq!(
        decode(&no_colors),
        Err(DecodeError::Invalid("a frame has no colors"))
    );
}
