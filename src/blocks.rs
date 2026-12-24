//! The structure of a GIF file: a header, then blocks for images and extensions.

use crate::area::Area;
use crate::DecodeError;

const TRAILER: u8 = 0x3b;
const IMAGE: u8 = 0x2c;
const EXTENSION: u8 = 0x21;
const PLAIN_TEXT: u8 = 0x01;
const GRAPHIC_CONTROL: u8 = 0xf9;
const APPLICATION: u8 = 0xff;

/// What happens to the area of a frame before the next one is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disposal {
    Keep,
    /// The area becomes transparent. The specification says that it gets the background color,
    /// but no common viewer does that.
    Clear,
    /// The area goes back to what it was before the frame.
    Restore,
}

/// The settings that an extension gives for the frame that follows it.
#[derive(Clone, Copy)]
struct Control {
    disposal: Disposal,
    delay: u16,
    transparent: Option<u8>,
}

const DEFAULT_CONTROL: Control = Control {
    disposal: Disposal::Keep,
    delay: 0,
    transparent: None,
};

/// A frame as it is stored.
pub struct StoredFrame<'a> {
    /// Where the frame goes. This can reach outside the canvas.
    pub area: Area,
    pub is_interlaced: bool,
    pub disposal: Disposal,
    /// In hundredths of a second.
    pub delay: u16,
    pub transparent: Option<u8>,
    /// The colors, with three bytes for each.
    pub colors: Option<&'a [u8]>,
    pub min_code_size: u8,
    /// The compressed pixels, still split into sub-blocks.
    pub data: &'a [u8],
    /// Whether the file ends in the middle of the compressed pixels.
    pub is_truncated: bool,
}

/// Reads the blocks of a file one after the other.
pub struct Blocks<'a> {
    rest: &'a [u8],
    /// The size in the header, which can be zero.
    pub width: usize,
    pub height: usize,
    global_colors: Option<&'a [u8]>,
    /// The number of times to repeat the animation, if there was one so far. Zero means forever.
    pub repeats: Option<u16>,
}

impl<'a> Blocks<'a> {
    pub fn of_file(file: &'a [u8]) -> Result<Self, DecodeError> {
        let signature = &file[..file.len().min(6)];
        if !b"GIF87a".starts_with(signature) && !b"GIF89a".starts_with(signature) {
            return Err(DecodeError::NotGif);
        }
        let mut blocks = Blocks {
            rest: file,
            width: 0,
            height: 0,
            global_colors: None,
            repeats: None,
        };
        blocks.take(6)?;
        blocks.width = blocks.number()?;
        blocks.height = blocks.number()?;
        let flags = blocks.byte()?;
        // The background color and the pixel aspect ratio, which viewers ignore.
        blocks.take(2)?;
        blocks.global_colors = blocks.colors(flags)?;
        Ok(blocks)
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8], DecodeError> {
        let (taken, rest) = self
            .rest
            .split_at_checked(length)
            .ok_or(DecodeError::Truncated)?;
        self.rest = rest;
        Ok(taken)
    }

    fn byte(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take(1)?[0])
    }

    fn number(&mut self) -> Result<usize, DecodeError> {
        let bytes = self.take(2)?;
        Ok(usize::from(u16::from_le_bytes([bytes[0], bytes[1]])))
    }

    /// Reads a color table if the flags say that there is one.
    fn colors(&mut self, flags: u8) -> Result<Option<&'a [u8]>, DecodeError> {
        if flags & 0x80 == 0 {
            return Ok(None);
        }
        self.take(3 << ((flags & 7) + 1)).map(Some)
    }

    /// Finds the next frame, or `None` at the end of the file.
    pub fn next_frame(&mut self) -> Result<Option<StoredFrame<'a>>, DecodeError> {
        let mut control = DEFAULT_CONTROL;
        // Many files lack the trailer, so the end of the data is fine too.
        while !self.rest.is_empty() {
            match self.byte()? {
                TRAILER => self.rest = &[],
                IMAGE => return self.image(control).map(Some),
                EXTENSION => match self.byte()? {
                    GRAPHIC_CONTROL => {
                        let settings = self.sub_block()?;
                        if let &[flags, low, high, transparent, ..] = settings {
                            control = Control {
                                disposal: match flags >> 2 & 7 {
                                    2 => Disposal::Clear,
                                    // Some old programs wrote 4 for this.
                                    3 | 4 => Disposal::Restore,
                                    _ => Disposal::Keep,
                                },
                                delay: u16::from_le_bytes([low, high]),
                                transparent: (flags & 1 != 0).then_some(transparent),
                            };
                        }
                        if !settings.is_empty() {
                            self.skip_sub_blocks()?;
                        }
                    }
                    APPLICATION => {
                        let name = self.sub_block()?;
                        if name == b"NETSCAPE2.0" || name == b"ANIMEXTS1.0" {
                            self.looping()?;
                        } else if !name.is_empty() {
                            self.skip_sub_blocks()?;
                        }
                    }
                    PLAIN_TEXT => {
                        // Viewers don't show the text, but the settings were meant for it.
                        control = DEFAULT_CONTROL;
                        self.skip_sub_blocks()?;
                    }
                    _ => self.skip_sub_blocks()?,
                },
                // Some files have too many ends of blocks.
                0 => {}
                _ => return Err(DecodeError::Invalid("an unknown kind of block")),
            }
        }
        Ok(None)
    }

    /// Reads a sub-block. It is empty at the end of its block.
    fn sub_block(&mut self) -> Result<&'a [u8], DecodeError> {
        let length = self.byte()?;
        self.take(usize::from(length))
    }

    fn skip_sub_blocks(&mut self) -> Result<(), DecodeError> {
        while !self.sub_block()?.is_empty() {}
        Ok(())
    }

    fn looping(&mut self) -> Result<(), DecodeError> {
        loop {
            match self.sub_block()? {
                [] => return Ok(()),
                &[1, low, high, ..] => self.repeats = Some(u16::from_le_bytes([low, high])),
                _ => {}
            }
        }
    }

    fn image(&mut self, control: Control) -> Result<StoredFrame<'a>, DecodeError> {
        let area = Area {
            left: self.number()?,
            top: self.number()?,
            width: self.number()?,
            height: self.number()?,
        };
        let flags = self.byte()?;
        let colors = self.colors(flags)?.or(self.global_colors);
        let min_code_size = self.byte()?;
        let start = self.rest;
        let is_truncated = self.skip_sub_blocks().is_err();
        if is_truncated {
            self.rest = &[];
        }
        Ok(StoredFrame {
            area,
            is_interlaced: flags & 0x40 != 0,
            disposal: control.disposal,
            delay: control.delay,
            transparent: control.transparent,
            colors,
            min_code_size,
            data: &start[..start.len() - self.rest.len()],
            is_truncated,
        })
    }
}
