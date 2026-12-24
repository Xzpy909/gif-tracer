//! Decodes a GIF file to one RGBA PAM file with all the frames below each other, and prints the
//! time.
//!
//! `cargo run --release --example gif2pam -- input.gif output.pam`

use gif_tracer::Animation;
use std::error::Error;
use std::io::Write;
use std::time::{Duration, Instant};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, output] = args.as_slice() else {
        return Err("usage: gif2pam <input.gif> <output.pam>".into());
    };
    let file = std::fs::read(input)?;
    let mut time = Duration::ZERO;
    let mut start = Instant::now();
    let animation = Animation::open(&file)?;
    let (width, height) = (animation.width(), animation.height());
    let count = animation.frame_count();

    let mut out = std::io::BufWriter::new(std::fs::File::create(output)?);
    write!(
        out,
        "P7\nWIDTH {width}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
        u64::from(height) * count as u64
    )?;
    for frame in animation.frames() {
        let frame = frame?;
        time += start.elapsed();
        out.write_all(&frame.pixels)?;
        start = Instant::now();
    }
    out.flush()?;
    println!(
        "{count} frames of {width}x{height} in {:.4} s",
        time.as_secs_f64()
    );
    Ok(())
}
