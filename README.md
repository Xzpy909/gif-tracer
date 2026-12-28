<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/gif-tracer-logo-dark.svg">
    <img src="assets/gif-tracer-logo-light.svg" alt="gif-tracer" width="480">
  </picture>
</p>

# gif-tracer

A GIF encoder and decoder in pure Rust, for still images and animations, with no dependencies and no
`unsafe` code.

```rust
use gif_tracer::{decode, encode, ColorType, Dithering};

let gif = encode(&pixels, width, height, ColorType::Rgba8, Dithering::Diffusion)?;
let image = decode(&gif)?;
```

The encoder takes 8-bit RGB or RGBA pixels and returns a complete `.gif` file. Images with up to 256
colors keep every pixel exactly. For others, it chooses the best colors. `Dithering::Diffusion` mixes
them in a fine pattern to look like the missing ones, and `Dithering::None` makes smaller files. A
GIF has no partial transparency, so pixels with an alpha below 128 become transparent and all others
opaque.

The decoder returns RGBA pixels, or RGB if no pixel is transparent. A small file can hold a very
large image, so check the size with `read_info` before decoding files from people you don't trust.

Animations are made and read frame by frame. Every frame that you add or get is the whole picture,
as RGBA pixels. The encoder stores only what changes, and frames can have their own colors.

```rust
use gif_tracer::{Animation, AnimationEncoder, Dithering};

let mut encoder = AnimationEncoder::new(width, height, 0, Dithering::Diffusion)?; // 0 plays forever
encoder.add_frame(&first, 100)?; // for 100 ms
encoder.add_frame(&second, 100)?;
let gif = encoder.finish()?;

for frame in Animation::open(&gif)?.frames() {
    let frame = frame?;
    show(&frame.pixels, frame.duration);
}
```

If a file is damaged, you get the frames before the damage and then an error. Small mistakes that
are common in GIF files, such as a missing end, are not errors.

To try it on a file, convert the image to PPM or PAM first. More than one makes an animation:

```
ffmpeg -i input.png input.ppm
cargo run --release --example ppm2gif -- output.gif input.ppm
cargo run --release --example ppm2gif -- --delay 40 animation.gif frame1.ppm frame2.ppm
cargo run --release --example gif2pam -- animation.gif frames.pam
```

## Compared with other encoders

Averages over 9 color photos and drawings, and the total size of the files. "Seen from a distance"
compares the images after a slight blur, which is what dithering is for. Higher PSNR is better.

| Encoder | Size | PSNR | PSNR seen from a distance | Time |
|---|---:|---:|---:|---:|
| gif-tracer `None` | 2,569 kB | 39.2 dB | 46.4 dB | 0.5 s |
| ImageMagick, no dithering | 2,721 kB | 37.9 dB | 45.2 dB | 1.2 s |
| FFmpeg, no dithering | 2,863 kB | 37.2 dB | 42.7 dB | 1.6 s |
| gif-tracer `Diffusion` | 3,059 kB | 36.0 dB | 50.1 dB | 0.7 s |
| ImageMagick, Floyd-Steinberg | 2,990 kB | 35.1 dB | 51.4 dB | 1.3 s |
| FFmpeg, Floyd-Steinberg | 3,078 kB | 36.2 dB | 44.5 dB | 2.0 s |

Measured with ImageMagick 6.9.12 and FFmpeg 6.1.1 on a 4-core cloud machine. Their times include
starting the program and reading and writing the files, so only large differences mean anything.

Encoding takes about 3.5 bytes of memory per pixel, and an animation about 12 for each pixel of one
frame, besides the file itself and the pixels that you pass in.

Decoding a 3000x2000 image takes about 50 ms, and the [`gif`](https://crates.io/crates/gif) crate
takes 57 ms for the same file.

## Tests

`cargo test` checks files that are made by hand, round trips and many damaged files. To compare
with ImageMagick as well, install it and run `cargo test -- --ignored`.

## License

MIT or Apache 2.0, at your option. The code is original, and written from the GIF89a specification.
The credits are in [NOTICE](NOTICE).
