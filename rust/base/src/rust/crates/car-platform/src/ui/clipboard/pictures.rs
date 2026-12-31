//! A picture on the clipboard, and the files copied in Explorer: what a message takes besides words (AdvancedEditor.cs
//! PasteImages). The list of files is read here and not by the shell's own function, which believes every length in it.
use super::{Open, System};
use crate::ui::{Apartment, thumb};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::Win32::{
    Foundation::HGLOBAL,
    Graphics::{
        Gdi::{BITMAP, GetObjectW, HBITMAP, HGDIOBJ},
        Imaging::{IWICBitmap, WICBitmapIgnoreAlpha},
    },
    System::{
        DataExchange::{GetClipboardData, IsClipboardFormatAvailable},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::{CF_BITMAP, CF_HDROP},
    },
};

pub trait Pictures {
    /// The files copied in Explorer; None where it holds none.
    fn files(&mut self) -> Option<Vec<PathBuf>>;
    /// The picture on it, written to `to` as a PNG. False where it holds none, or that could not be done.
    fn save(&mut self, to: &Path) -> bool;
}

/// A DROPFILES and the names behind it: how far in they start, a point, two flags, the second one for 16-bit letters; each
/// name ends with a nought, the last with two.
fn parse(bytes: &[u8]) -> Vec<PathBuf> {
    let word = |at: usize| {
        let four = bytes.get(at..at + 4)?;
        Some(u32::from_le_bytes(four.try_into().ok()?))
    };
    let (Some(start), Some(wide)) = (word(0), word(16)) else {
        return vec![];
    };
    let Some(names) = bytes.get(start as usize..) else {
        return vec![];
    };
    if wide == 0 {
        let mut at = 0;
        return names
            .split(|b| *b == 0)
            .take_while(|name| !name.is_empty())
            .map_while(|name| {
                let read = crate::shortcut::ansi_at(names, at)?;
                at += name.len() + 1;
                Some(read.into())
            })
            .collect();
    }
    let units: Vec<u16> = names
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| u16::from_le_bytes(*b))
        .collect();
    units
        .split(|unit| *unit == 0)
        .take_while(|name| !name.is_empty())
        .map(|name| OsString::from_wide(name).into())
        .collect()
}
/// The names in the memory of a drop or a copy, which stays its owner's.
///
/// # Safety
/// `memory` is null or a global block nobody frees during the call.
pub(in crate::ui) unsafe fn names(memory: HGLOBAL) -> Vec<PathBuf> {
    // SAFETY: the block is locked while it is read, no further than Windows says it is long.
    unsafe {
        let start = GlobalLock(memory).cast::<u8>();
        if start.is_null() {
            return vec![];
        }
        let found = parse(std::slice::from_raw_parts(start, GlobalSize(memory)));
        let _ = GlobalUnlock(memory);
        found
    }
}

/// The picture's own copy; None for one of more pixels than are looked at.
///
/// # Safety
/// `picture` is a bitmap nobody deletes during the call.
unsafe fn copy(wic: &thumb::Wic, picture: HBITMAP) -> Option<IWICBitmap> {
    let mut size = BITMAP::default();
    // SAFETY: one structure of this frame, whose size is given; then a picture WIC copies during the call.
    unsafe {
        let read = GetObjectW(
            HGDIOBJ(picture.0),
            size_of::<BITMAP>() as i32,
            Some((&raw mut size).cast()),
        );
        let pixels =
            u64::from(size.bmWidth.unsigned_abs()) * u64::from(size.bmHeight.unsigned_abs());
        if read == 0 || pixels == 0 || pixels > thumb::MOST_PIXELS {
            return None;
        }
        wic.CreateBitmapFromHBITMAP(picture, Default::default(), WICBitmapIgnoreAlpha)
            .ok()
    }
}
impl System {
    fn picture(&self, wic: &thumb::Wic) -> Option<IWICBitmap> {
        let _open: Open = self.open()?;
        // SAFETY: the clipboard is open, and keeps what it hands out until it is closed, after the copy.
        unsafe { copy(wic, HBITMAP(GetClipboardData(CF_BITMAP.0.into()).ok()?.0)) }
    }
}
impl Pictures for System {
    fn files(&mut self) -> Option<Vec<PathBuf>> {
        // SAFETY: a question without a pointer.
        unsafe { IsClipboardFormatAvailable(CF_HDROP.0.into()) }.ok()?;
        let Some(_open) = self.open() else {
            return Some(vec![]);
        };
        // SAFETY: the clipboard is open, and keeps the block until it is closed.
        Some(unsafe {
            GetClipboardData(CF_HDROP.0.into()).map_or(vec![], |held| names(HGLOBAL(held.0)))
        })
    }
    fn save(&mut self, to: &Path) -> bool {
        // SAFETY: a question without a pointer.
        if unsafe { IsClipboardFormatAvailable(CF_BITMAP.0.into()) }.is_err() {
            return false;
        }
        let Ok(_apartment) = Apartment::enter() else {
            return false;
        };
        thumb::wic()
            .ok()
            .and_then(|wic| thumb::write(&wic, &self.picture(&wic)?, to).ok())
            .is_some()
    }
}

/// What Explorer puts beside a copy or a drag of `files`.
#[cfg(test)]
pub(in crate::ui) fn dropped(files: &[&str]) -> Vec<u8> {
    let mut bytes = vec![0; 20];
    bytes[0] = 20;
    bytes[16] = 1;
    let units = files.iter().flat_map(|f| f.encode_utf16().chain([0]));
    bytes.extend(units.chain([0]).flat_map(u16::to_le_bytes));
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};

    #[test]
    fn a_list_of_files_is_read_no_further_than_it_goes() {
        let two = dropped(&["C:\\a.png", "C:\\그림 b.jpg"]);
        let want = [PathBuf::from("C:\\a.png"), "C:\\그림 b.jpg".into()];
        assert_eq!(parse(&two), want);
        // Cut short anywhere, and with every length in it wrong: fewer names, never more memory.
        for end in 0..two.len() {
            assert!(parse(&two[..end]).len() <= 2);
        }
        for start in [21u32, 4000, u32::MAX] {
            let mut bad = two.clone();
            bad[..4].copy_from_slice(&start.to_le_bytes());
            parse(&bad);
        }
        assert!(parse(&dropped(&[])).is_empty());
        let mut narrow = vec![0; 20];
        narrow[0] = 20;
        narrow.extend(b"C:\\a.gif\0C:\\b.gif\0\0");
        assert_eq!(
            parse(&narrow),
            [PathBuf::from("C:\\a.gif"), "C:\\b.gif".into()]
        );
    }

    #[test]
    fn a_bitmap_becomes_a_png_without_its_unused_alpha() {
        let _apartment = Apartment::enter().unwrap();
        let wic = thumb::wic().unwrap();
        let file = std::env::temp_dir().join(format!("car-paste-{}.png", std::process::id()));
        let pixels = [10u8, 20, 30, 0].repeat(6);
        // SAFETY: a picture of three by two with bytes enough, deleted after its copy was made.
        let held = unsafe {
            let made = CreateBitmap(3, 2, 1, 32, Some(pixels.as_ptr().cast()));
            let held = copy(&wic, made);
            let _ = DeleteObject(HGDIOBJ(made.0));
            assert!(copy(&wic, HBITMAP::default()).is_none());
            held.unwrap()
        };
        thumb::write(&wic, &held, &file).unwrap();
        let back = crate::ui::Drawing::new().unwrap().read_png(&file).unwrap();
        assert_eq!((back.width, back.height), (3, 2));
        assert_eq!(back.pixel(2, 1), [10, 20, 30, 255]);
        let nowhere = file.join("in-a-file.png");
        assert!(thumb::write(&wic, &held, &nowhere).is_err());
        std::fs::remove_file(&file).unwrap();
    }
}
