//! ImageMagick must show the same pixels.

use crate::animation::{encoded, moving_square};
use crate::builder::*;
use crate::images::gradient;
use gif_tracer::Animation;
use std::io::Write;
use std::process::{Command, Stdio};

/// Lets ImageMagick turn data into something else.
fn convert(args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut child = Command::new("convert")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("ImageMagick must be installed");
    let mut stdin = child.stdin.take().unwrap();
    let input = input.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    assert!(output.status.success());
    output.stdout
}

fn assert_plays_the_same(file: &[u8], what: &str) {
    let theirs = convert(&["gif:-", "-coalesce", "-depth", "8", "rgba:-"], file);
    let mut ours = Vec::new();
    for frame in Animation::open(file).unwrap().frames() {
        ours.extend(frame.unwrap().pixels);
    }
    assert_eq!(ours.len(), theirs.len(), "{what}");
    let pairs = ours.chunks_exact(4).zip(theirs.chunks_exact(4));
    for (i, (ours, theirs)) in pairs.enumerate() {
        let is_clear = ours[3] == 0 && theirs[3] == 0;
        assert!(
            is_clear || ours == theirs,
            "{what}, pixel {i}: {ours:?}, {theirs:?}"
        );
    }
}

#[test]
#[ignore = "needs ImageMagick"]
fn shows_our_files() {
    for has_background in [true, false] {
        let file = encoded(75, 53, &moving_square(has_background), 40);
        assert_plays_the_same(&file, "moving square");
    }
    let mut second = gradient(300, 200);
    second.reverse();
    for pixel in second.chunks_exact_mut(4) {
        pixel.reverse();
    }
    let file = encoded(300, 200, &[gradient(300, 200), second], 40);
    assert_plays_the_same(&file, "gradient");
}

#[test]
#[ignore = "needs ImageMagick"]
fn makes_files_that_we_read() {
    let size = ["-size", "300x200", "-depth", "8", "rgba:-"];
    for options in [
        &["-interlace", "none"][..],
        &["-interlace", "gif"],
        &["-colors", "7"],
    ] {
        let args = [&size[..], options, &["gif:-"]].concat();
        let file = convert(&args, &gradient(300, 200));
        assert_plays_the_same(&file, &format!("{options:?}"));
    }
}

#[test]
#[ignore = "needs ImageMagick"]
fn removes_frames_in_the_same_way() {
    for disposal in 0..=3 {
        let file = [
            header(5, 4),
            control(1, 5, Some(3)),
            image([0, 0, 5, 4], &[0; 20]),
            control(disposal, 5, Some(3)),
            image([1, 1, 2, 2], &[1, 3, 1, 1]),
            control(disposal, 5, Some(3)),
            image([2, 2, 3, 2], &[2, 2, 3, 2, 2, 2]),
            control(1, 5, Some(3)),
            image([0, 0, 1, 1], &[1]),
            TRAILER.to_vec(),
        ]
        .concat();
        assert_plays_the_same(&file, &format!("disposal {disposal}"));
    }
}
