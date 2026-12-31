//! What is laid round a box, and how a line is drawn: values, with nothing of Direct2D in them.

use std::sync::atomic::{AtomicU64, Ordering};

/// Bytes to be laid round a box: a shadow, a well, a halo. Its corners are drawn as they are, its sides stretched
/// along their length by the one pixel in the middle, its centre only where it holds something.
#[derive(Debug)]
pub struct Stamp {
    pub(super) id: u64,
    pub(super) width: u32,
    pub(super) height: u32,
    /// Blue, green, red, alpha; premultiplied; rows from the top.
    pub(super) pixels: Box<[u8]>,
    /// How much of each side is corner; what is left between them is stretched.
    pub(super) across: (u32, u32),
    pub(super) down: (u32, u32),
    /// Nothing is in the middle of it.
    pub(super) hollow: bool,
}

impl Stamp {
    /// None where the bytes are not `width` by `height`, or the corners do not leave a pixel between them.
    pub fn new(
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        across: (u32, u32),
        down: (u32, u32),
    ) -> Option<Stamp> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        // A row's bytes are counted in 32 bits by Direct2D, so a width past that is refused with the rest.
        let bytes = width.checked_mul(4)? as usize;
        let fits = pixels.len() == bytes.checked_mul(height as usize)?
            && across.0.checked_add(across.1)? < width
            && down.0.checked_add(down.1)? < height;
        if !fits {
            return None;
        }
        let hollow = (down.0..height - down.1).all(|y| {
            (across.0..width - across.1)
                .all(|x| pixels[y as usize * bytes + x as usize * 4 + 3] == 0)
        });
        Some(Stamp {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            width,
            height,
            pixels: pixels.into(),
            across,
            down,
            hollow,
        })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

/// How a line is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub width: f32,
    /// Its ends and corners are round (a check mark, an arrow).
    pub round: bool,
}

impl Stroke {
    pub const fn plain(width: f32) -> Stroke {
        Stroke {
            width,
            round: false,
        }
    }
}
