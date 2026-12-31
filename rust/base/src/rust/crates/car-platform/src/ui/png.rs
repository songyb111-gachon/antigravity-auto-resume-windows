//! PNG files: what a render job writes and what a comparison reads (WINDOW-DESIGN.md 5, step W0c). Windows' own codec
//! (WIC), no colour profile and no time in the file, so the same picture is the same bytes.

use std::path::Path;

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::core::HSTRING;

use super::{DrawError, Drawing, Drawn, Step};

/// A picture in memory: blue, green, red and alpha of each pixel, the colours whole and not multiplied by the alpha,
/// rows from the top.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

impl Picture {
    /// All of one colour, as a pixel has it.
    pub fn of(width: u32, height: u32, pixel: [u8; 4]) -> Picture {
        Picture {
            width,
            height,
            bytes: pixel.repeat(width as usize * height as usize),
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let at = (y as usize * self.width as usize + x as usize) * 4;
        self.bytes[at..].first_chunk().copied().unwrap_or_default()
    }
}

impl Drawing {
    /// Writes `picture` to `file`, which says it was made at `dpi` dots to the inch.
    pub fn write_png(&self, file: &Path, picture: &Picture, dpi: f64) -> Drawn<()> {
        let Picture {
            width,
            height,
            ref bytes,
        } = *picture;
        let wic = &self.0.wic;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        // SAFETY: calls on objects this frame made, in the order the encoder asks for, with structures and bytes that
        // outlive each call; WritePixels is given whole rows (`stride`) and the slice's own length.
        unsafe {
            let stream = wic.CreateStream().step("CreateStream")?;
            stream
                .InitializeFromFilename(
                    &HSTRING::from(file),
                    windows::Win32::Foundation::GENERIC_WRITE.0,
                )
                .step("InitializeFromFilename")?;
            let encoder = wic
                .CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())
                .step("CreateEncoder")?;
            encoder
                .Initialize(&stream, WICBitmapEncoderNoCache)
                .step("encoder.Initialize")?;
            let mut frame = None;
            encoder
                .CreateNewFrame(&mut frame, std::ptr::null_mut())
                .step("CreateNewFrame")?;
            let frame = frame.ok_or(DrawError {
                step: "CreateNewFrame",
                code: 0,
            })?;
            frame.Initialize(None).step("frame.Initialize")?;
            frame.SetSize(width, height).step("SetSize")?;
            frame.SetResolution(dpi, dpi).step("SetResolution")?;
            frame.SetPixelFormat(&mut format).step("SetPixelFormat")?;
            frame
                .WritePixels(height, width * 4, bytes)
                .step("WritePixels")?;
            frame.Commit().step("frame.Commit")?;
            encoder.Commit().step("encoder.Commit")
        }
    }

    /// The picture in `file`; of an animated one, its first.
    pub fn read_png(&self, file: &Path) -> Drawn<Picture> {
        let wic = &self.0.wic;
        // SAFETY: calls on objects this frame made; CopyPixels is given a buffer of exactly the picture's rows.
        unsafe {
            let decoder = wic
                .CreateDecoderFromFilename(
                    &HSTRING::from(file),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnDemand,
                )
                .step("CreateDecoderFromFilename")?;
            let frame = decoder.GetFrame(0).step("GetFrame")?;
            let read = wic.CreateFormatConverter().step("CreateFormatConverter")?;
            read.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .step("converter.Initialize")?;
            let (mut width, mut height) = (0, 0);
            read.GetSize(&mut width, &mut height).step("GetSize")?;
            let mut bytes = vec![0; width as usize * height as usize * 4];
            read.CopyPixels(std::ptr::null(), width * 4, &mut bytes)
                .step("CopyPixels")?;
            Ok(Picture {
                width,
                height,
                bytes,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_comes_back_as_it_was_and_the_same_one_is_the_same_file() {
        let drawing = Drawing::new().unwrap();
        let folder = std::env::temp_dir().join(format!("car-png-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut picture = Picture::of(7, 5, [10, 20, 30, 255]);
        picture.bytes[0..4].copy_from_slice(&[1, 2, 3, 0]);
        picture.bytes[4..8].copy_from_slice(&[200, 100, 50, 128]);
        let files = ["one.png", "two.png"].map(|name| folder.join(name));
        for file in &files {
            drawing.write_png(file, &picture, 144.0).unwrap();
        }
        let back = drawing.read_png(&files[0]).unwrap();
        assert_eq!(back.pixel(1, 0), [200, 100, 50, 128]);
        assert_eq!(back, picture);
        let [one, two] = files.map(|file| std::fs::read(file).unwrap());
        assert_eq!(one, two);
        assert!(drawing.read_png(&folder.join("none.png")).is_err());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
