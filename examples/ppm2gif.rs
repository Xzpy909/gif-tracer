//! Encodes binary PPM (P6) or RGBA PAM (P7) files, and prints the size and time.
//!
//! `cargo run --release --example ppm2gif -- [--no-dithering] [--delay <ms>] output.gif <input>...`
//!
//! With more than one input the output is an animation that plays forever.

use gif_tracer::{encode, AnimationEncoder, ColorType, Dithering};
use std::error::Error;
use std::time::Instant;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut dithering = Dithering::Diffusion;
    if args.first().is_some_and(|a| a == "--no-dithering") {
        dithering = Dithering::None;
        args.remove(0);
    }
    let mut delay = 100;
    if args.len() > 1 && args[0] == "--delay" {
        delay = args[1].parse()?;
        args.drain(..2);
    }
    let [output, inputs @ ..] = args.as_slice() else {
        return Err(
            "usage: ppm2gif [--no-dithering] [--delay <ms>] <output.gif> <input>...".into(),
        );
    };

    let gif;
    let mut time;
    if let [input] = inputs {
        let file = std::fs::read(input)?;
        let (width, height, color_type, pixels) = parse(&file).ok_or("not a PPM or PAM")?;
        let start = Instant::now();
        gif = encode(pixels, width, height, color_type, dithering)?;
        time = start.elapsed();
    } else {
        let mut encoder = None;
        time = std::time::Duration::ZERO;
        for input in inputs {
            let file = std::fs::read(input)?;
            let (width, height, color_type, pixels) = parse(&file).ok_or("not a PPM or PAM")?;
            let pixels = match color_type {
                ColorType::Rgba8 => pixels.to_vec(),
                ColorType::Rgb8 => {
                    let pixels = pixels.chunks_exact(3);
                    pixels.flat_map(|p| [p[0], p[1], p[2], 255]).collect()
                }
            };
            let start = Instant::now();
            if encoder.is_none() {
                encoder = Some(AnimationEncoder::new(width, height, 0, dithering)?);
            }
            if let Some(encoder) = &mut encoder {
                encoder.add_frame(&pixels, delay)?;
            }
            time += start.elapsed();
        }
        let start = Instant::now();
        gif = encoder.ok_or("no input files")?.finish()?;
        time += start.elapsed();
    }
    std::fs::write(output, &gif)?;
    println!("{} bytes in {:.3} s", gif.len(), time.as_secs_f64());
    Ok(())
}

fn parse(file: &[u8]) -> Option<(u32, u32, ColorType, &[u8])> {
    if file.starts_with(b"P7") {
        let end = file.windows(7).position(|w| w == b"ENDHDR\n")? + 7;
        let header = std::str::from_utf8(&file[..end]).ok()?;
        let field = |name: &str| -> Option<u32> {
            let line = header.lines().find_map(|l| l.strip_prefix(name))?;
            line.trim().parse().ok()
        };
        let color_type = match (field("DEPTH ")?, field("MAXVAL ")?) {
            (3, 255) => ColorType::Rgb8,
            (4, 255) => ColorType::Rgba8,
            _ => return None,
        };
        return Some((
            field("WIDTH ")?,
            field("HEIGHT ")?,
            color_type,
            &file[end..],
        ));
    }

    // "P6", width, height and 255, each followed by one space or line break.
    let mut rest = file.strip_prefix(b"P6")?.trim_ascii_start();
    let mut numbers = [0u32; 3];
    for number in &mut numbers {
        let end = rest.iter().position(u8::is_ascii_whitespace)?;
        *number = std::str::from_utf8(&rest[..end]).ok()?.parse().ok()?;
        rest = &rest[end + 1..];
    }
    let [width, height, max] = numbers;
    (max == 255).then_some((width, height, ColorType::Rgb8, rest))
}
