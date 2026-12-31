//! A small picture of a picture file, for the well a message shows it in (AdvancedEditor.cs Thumbnail). The file is somebody
//! else's: its first bytes say what it is, only that codec of Windows' reads it, and one that is damaged, too large or of no
//! kind taken has no small picture, which is no fault.
use super::{Apartment, DrawError, Drawn, Step, painter::Stamp};
use std::{fs::File, io::Read, path::Path};
use windows::{
    Win32::{
        Foundation::GENERIC_WRITE,
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatGif, GUID_ContainerFormatJpeg,
            GUID_ContainerFormatPng, GUID_ContainerFormatWebp, GUID_WICPixelFormat32bppPBGRA,
            IWICBitmap, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
            WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
            WICDecodeMetadataCacheOnDemand,
        },
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{GUID, HSTRING},
};

pub(super) type Wic = IWICImagingFactory;
/// The caller is in an apartment for as long as it is used.
pub(super) fn wic() -> Drawn<Wic> {
    // SAFETY: a class of Windows' own, made for the calling thread.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
        .step("WICImagingFactory")
}

/// Of a picture with more of them (134 million: a camera's 108 are fewer) no small one is made. A file of a few megabytes
/// can say that it is any size.
pub const MOST_PIXELS: u64 = 1 << 27;

/// What a picture's first twelve bytes say it is, never its name (images.py `kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
    Gif,
    Webp,
}
impl Kind {
    pub fn of(head: &[u8]) -> Option<Kind> {
        if head.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Kind::Png)
        } else if head.starts_with(&[0xff, 0xd8, 0xff]) {
            Some(Kind::Jpeg)
        } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
            Some(Kind::Gif)
        } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
            Some(Kind::Webp)
        } else {
            None
        }
    }
    fn format(self) -> GUID {
        match self {
            Kind::Png => GUID_ContainerFormatPng,
            Kind::Jpeg => GUID_ContainerFormatJpeg,
            Kind::Gif => GUID_ContainerFormatGif,
            Kind::Webp => GUID_ContainerFormatWebp,
        }
    }
}

/// `side` square at most with its shape kept, and never larger than it is.
fn within((wide, high): (u32, u32), side: u32) -> (u32, u32) {
    let share = (f64::from(side) / f64::from(wide))
        .min(f64::from(side) / f64::from(high))
        .min(1.);
    let of = |length: u32| ((f64::from(length) * share).round_ties_even() as u32).max(1);
    (of(wide), of(high))
}

/// The picture in `file`, `side` pixels square at most. The file is read whole and let go before anything is made of it; one
/// of more than `most` bytes is not read. Takes as long as the picture is large: not for the thread of a window.
pub fn thumbnail(file: &Path, most: u64, side: u32) -> Option<Stamp> {
    let mut bytes = Vec::new();
    let mut open = File::open(file).ok()?.take(most.saturating_add(1));
    open.read_to_end(&mut bytes).ok()?;
    drop(open);
    if bytes.len() as u64 > most {
        return None;
    }
    let _apartment = Apartment::enter().ok()?;
    small(&bytes, side).ok()
}
fn small(bytes: &[u8], side: u32) -> Drawn<Stamp> {
    let no = |step| DrawError { step, code: 0 };
    let kind = Kind::of(bytes).ok_or(no("no kind of picture"))?;
    let wic = wic()?;
    // SAFETY: calls on objects this frame made, in the order each asks for; `bytes` outlives the stream over it, and
    // CopyPixels is given a buffer of exactly the rows it is told of.
    unsafe {
        let stream = wic.CreateStream().step("CreateStream")?;
        stream
            .InitializeFromMemory(bytes)
            .step("InitializeFromMemory")?;
        let decoder = wic
            .CreateDecoder(&kind.format(), std::ptr::null())
            .step("CreateDecoder")?;
        decoder
            .Initialize(&stream, WICDecodeMetadataCacheOnDemand)
            .step("decoder.Initialize")?;
        let frame = decoder.GetFrame(0).step("GetFrame")?;
        let (mut wide, mut high) = (0, 0);
        frame.GetSize(&mut wide, &mut high).step("GetSize")?;
        let pixels = u64::from(wide) * u64::from(high);
        if pixels == 0 || pixels > MOST_PIXELS {
            return Err(no("the picture's size"));
        }
        let (wide, high) = within((wide, high), side.max(1));
        let read = wic.CreateFormatConverter().step("CreateFormatConverter")?;
        read.Initialize(
            &frame,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .step("converter.Initialize")?;
        let scaler = wic.CreateBitmapScaler().step("CreateBitmapScaler")?;
        scaler
            .Initialize(&read, wide, high, WICBitmapInterpolationModeFant)
            .step("scaler.Initialize")?;
        let mut picture = vec![0; wide as usize * high as usize * 4];
        scaler
            .CopyPixels(std::ptr::null(), wide * 4, &mut picture)
            .step("CopyPixels")?;
        Stamp::new(wide, high, picture, (0, 0), (0, 0)).ok_or(no("the small picture's size"))
    }
}

/// Writes `picture` to a new PNG at `to`, which is not left there where that fails.
pub(super) fn write(wic: &Wic, picture: &IWICBitmap, to: &Path) -> Drawn<()> {
    let made = encode(wic, picture, to);
    if made.is_err() {
        let _ = std::fs::remove_file(to);
    }
    made
}
fn encode(wic: &Wic, picture: &IWICBitmap, to: &Path) -> Drawn<()> {
    // SAFETY: calls on objects this frame made, in the order the encoder asks for; the picture outlives them.
    unsafe {
        let stream = wic.CreateStream().step("CreateStream")?;
        stream
            .InitializeFromFilename(&HSTRING::from(to), GENERIC_WRITE.0)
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
        frame
            .WriteSource(picture, std::ptr::null())
            .step("WriteSource")?;
        frame.Commit().step("frame.Commit")?;
        encoder.Commit().step("encoder.Commit")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{Drawing, png::Picture};

    fn file(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("car-thumb-{}-{name}", std::process::id()))
    }
    /// A GIF of one pixel, as small as they come.
    const GIF: &[u8] =
        b"GIF89a\x01\0\x01\0\x80\0\0\x0a\x14\x1e\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;";

    #[test]
    fn a_picture_keeps_its_shape_and_a_small_one_its_size() {
        assert_eq!(within((640, 480), 64), (64, 48));
        assert_eq!(within((30, 20), 64), (30, 20));
        assert_eq!(within((1, 100_000), 64), (1, 64));
        let drawing = Drawing::new().unwrap();
        let path = file("shape.png");
        let mut picture = Picture::of(200, 100, [10, 20, 30, 255]);
        picture.bytes[..4].copy_from_slice(&[10, 20, 30, 255]);
        drawing.write_png(&path, &picture, 96.).unwrap();
        let made = thumbnail(&path, 1 << 20, 64).unwrap();
        assert_eq!(made.size(), (64, 32));
        assert_eq!(made.pixels()[..4], [10, 20, 30, 255]);
        let long = std::fs::metadata(&path).unwrap().len();
        assert!(thumbnail(&path, long, 64).is_some());
        assert!(thumbnail(&path, long - 1, 64).is_none(), "a byte too many");
        // The file is nobody's while its picture is looked at.
        std::fs::remove_file(&path).unwrap();
        assert!(thumbnail(&path, 1 << 20, 64).is_none());
    }

    #[test]
    fn half_clear_colours_are_multiplied_once() {
        let drawing = Drawing::new().unwrap();
        let path = file("clear.png");
        drawing
            .write_png(&path, &Picture::of(8, 8, [200, 100, 50, 128]), 96.)
            .unwrap();
        let made = thumbnail(&path, 1 << 20, 64).unwrap();
        std::fs::remove_file(&path).unwrap();
        let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
        let [b, g, r, a] = made.pixels()[..4] else {
            panic!()
        };
        assert!(near(b, 100) && near(g, 50) && near(r, 25) && a == 128);
    }

    #[test]
    fn bad_bytes_have_no_picture_and_do_no_harm() {
        let _apartment = Apartment::enter().unwrap();
        assert_eq!(small(GIF, 64).unwrap().size(), (1, 1));
        let drawing = Drawing::new().unwrap();
        let path = file("whole.png");
        drawing
            .write_png(&path, &Picture::of(40, 40, [1, 2, 3, 255]), 96.)
            .unwrap();
        let whole = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(small(&whole, 64).is_ok());
        for bytes in [&whole[..], GIF] {
            // Cut short, and with each byte turned: whatever comes of it, it comes back.
            for end in 0..bytes.len() {
                let _ = small(&bytes[..end], 64);
            }
            for at in 0..bytes.len() {
                let mut bad = bytes.to_vec();
                bad[at] ^= 0xff;
                let _ = small(&bad, 64);
            }
        }
        // The right first bytes and nothing behind them, and no picture at all.
        for head in [
            &b"\xff\xd8\xff\xe0"[..],
            b"RIFF\x04\0\0\0WEBP",
            b"GIF89a",
            b"\x89PNG\r\n\x1a\n",
            b"BM not taken",
            b"",
        ] {
            assert!(small(head, 64).is_err());
        }
    }

    /// The header of a PNG that says it is 60000 pixels square: not one row of it is asked for.
    #[test]
    fn a_picture_that_says_it_is_huge_is_not_decoded() {
        let _apartment = Apartment::enter().unwrap();
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |name: &[u8], data: &[u8]| {
            bytes.extend((data.len() as u32).to_be_bytes());
            let start = bytes.len();
            bytes.extend(name);
            bytes.extend(data);
            let mut crc = u32::MAX;
            for byte in &bytes[start..] {
                crc ^= u32::from(*byte);
                for _ in 0..8 {
                    crc = (crc >> 1) ^ if crc & 1 == 1 { 0xedb8_8320 } else { 0 };
                }
            }
            bytes.extend((!crc).to_be_bytes());
        };
        let side = 60_000u32.to_be_bytes();
        let mut head = [side, side].concat();
        head.extend([8, 6, 0, 0, 0]);
        chunk(b"IHDR", &head);
        chunk(b"IDAT", &[0x78, 0x9c, 3, 0, 0, 0, 0, 1]);
        chunk(b"IEND", &[]);
        let Err(why) = small(&bytes, 64) else {
            panic!()
        };
        assert_eq!(why.step, "the picture's size");
    }
}
