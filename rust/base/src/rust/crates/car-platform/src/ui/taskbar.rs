//! The icons a window gives the taskbar (src/gui/Marks.cs `TaskbarMark`): its own at rest, a frame of the mark while that
//! moves.
//!
//! Windows draws the taskbar's button from the window's big icon, and looks at it again only when the small one changes.
//! So a frame is the big icon, and then the small one is set again with the other of two handles to one image: the title
//! bar keeps every pixel, and the button takes the frame. What a frame shows and when the next is due is the caller's
//! (car-ui `controls::mark`); here is who owns which handle. The window keeps its own icons; every icon made here is
//! destroyed here, and only once the window holds the next.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetObjectW, HBITMAP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CopyIcon, CreateIconIndirect, DestroyIcon, GetIconInfo, HICON, ICON_BIG, ICON_SMALL, ICONINFO,
    SendMessageW, WM_GETICON, WM_SETICON,
};

/// A GDI bitmap of ours.
struct Bits(HBITMAP);

impl Drop for Bits {
    fn drop(&mut self) {
        // SAFETY: a bitmap this process made or was given to keep, in no device context, deleted once.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

/// An icon of ours.
#[derive(Debug)]
pub struct Icon(HICON);

impl Drop for Icon {
    fn drop(&mut self) {
        #[cfg(feature = "soak-tray")]
        if std::env::var_os("CAR_SOAK_KEEP_ICONS").is_some() {
            return;
        }
        // SAFETY: an icon this type made, destroyed once; whoever showed it has let go of it before.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

impl Icon {
    pub(super) fn handle(&self) -> HICON {
        self.0
    }

    /// Read both sizes of the multi-size installation icon before showing the window.
    pub fn installed(path: &std::path::Path) -> Option<(Icon, Icon)> {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetSystemMetrics, IMAGE_ICON, LR_LOADFROMFILE, LoadImageW, SM_CXICON, SM_CXSMICON,
        };
        let path = windows::core::HSTRING::from(path.as_os_str());
        let load = |metric| {
            // SAFETY: the path is held across LoadImageW. LR_SHARED is absent,
            // so each IMAGE_ICON result is one HICON for Icon to destroy.
            unsafe {
                let size = GetSystemMetrics(metric);
                let loaded =
                    LoadImageW(None, &path, IMAGE_ICON, size, size, LR_LOADFROMFILE).ok()?;
                Some(Icon(HICON(loaded.0)))
            }
        };
        Some((load(SM_CXICON)?, load(SM_CXSMICON)?))
    }

    /// `pixels` are `size` by `size`, from the top, blue first, not premultiplied.
    pub fn new(size: u32, pixels: &[u8]) -> Option<Icon> {
        let side = i32::try_from(size)
            .ok()
            .filter(|side| (1..=1024).contains(side))?;
        let bytes = size as usize * size as usize * 4;
        if pixels.len() != bytes {
            return None;
        }
        let header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: side,
                biHeight: -side,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: the header is complete and lives through the call; no device context and no file is handed in.
        let colour =
            unsafe { CreateDIBSection(None, &header, DIB_RGB_COLORS, &mut bits, None, 0) }.ok()?;
        let colour = Bits(colour);
        if bits.is_null() {
            return None;
        }
        // SAFETY: the section is `side` rows of `side` four-byte pixels, which is the length checked above, and no one
        // else has it.
        unsafe { std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u8>(), bytes) };
        // What is seen is the alpha's; the mask only has to be there.
        let clear = vec![0u8; size.div_ceil(16) as usize * 2 * size as usize];
        // SAFETY: a bitmap of one bit a pixel whose rows are whole words, as `clear` was sized.
        let mask = unsafe { CreateBitmap(side, side, 1, 1, Some(clear.as_ptr().cast())) };
        if mask.is_invalid() {
            return None;
        }
        let mask = Bits(mask);
        let info = ICONINFO {
            fIcon: true.into(),
            hbmMask: mask.0,
            hbmColor: colour.0,
            ..Default::default()
        };
        // SAFETY: both bitmaps live through the call, which copies them.
        unsafe { CreateIconIndirect(&info) }.ok().map(Icon)
    }

    fn copy(of: HICON) -> Option<Icon> {
        // SAFETY: an icon the window holds; what comes back is ours.
        unsafe { CopyIcon(of) }.ok().map(Icon)
    }
}

/// How many pixels wide `icon` is.
fn width(icon: HICON) -> Option<u32> {
    let mut info = ICONINFO::default();
    // SAFETY: `icon` is one the window holds and `info` is ours; the two bitmaps it answers with are ours to delete.
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let (colour, mask) = (
        Some(info.hbmColor)
            .filter(|bits| !bits.is_invalid())
            .map(Bits),
        Some(info.hbmMask)
            .filter(|bits| !bits.is_invalid())
            .map(Bits),
    );
    let bits = colour.as_ref().or(mask.as_ref())?;
    let mut bitmap = BITMAP::default();
    // SAFETY: a bitmap that lives through the call, and a structure of exactly the size said.
    let read = unsafe {
        GetObjectW(
            bits.0.into(),
            size_of::<BITMAP>() as i32,
            Some((&raw mut bitmap).cast()),
        )
    };
    (read != 0).then_some(bitmap.bmWidth as u32)
}

/// Which of a window's two icons.
#[derive(Clone, Copy)]
enum Which {
    Big,
    Small,
}

/// A window's icons, and what stands in for them. It lives on the window's own thread and is dropped before the window
/// is gone.
#[derive(Debug)]
pub struct Button {
    window: HWND,
    /// The icons the window was made with: never ours.
    plain: Option<(HICON, HICON)>,
    /// A special day's, in their place.
    day: Option<(Icon, Icon)>,
    /// The frame that shows as the big icon.
    frame: Option<Icon>,
    /// What shows: nothing yet, or the caller's name of it. Nought is the window's own icon.
    key: Option<u64>,
    /// The second handle to the small icon's image.
    twin: Option<Icon>,
}

impl Button {
    /// Set the original icons before the first animation. Their owner keeps
    /// them alive until after the window has gone.
    pub fn originals(&self, icons: &(Icon, Icon)) {
        self.send(WM_SETICON, Which::Big, icons.0.0);
        self.send(WM_SETICON, Which::Small, icons.1.0);
    }

    /// For the window whose handle `window` is. Nothing is asked of it yet.
    pub fn new(window: isize) -> Button {
        Button {
            window: HWND(window as *mut _),
            plain: None,
            day: None,
            frame: None,
            key: None,
            twin: None,
        }
    }

    fn get(&self, which: Which) -> HICON {
        self.send(WM_GETICON, which, HICON::default())
    }

    fn send(&self, message: u32, which: Which, icon: HICON) -> HICON {
        let which = match which {
            Which::Big => ICON_BIG,
            Which::Small => ICON_SMALL,
        };
        // SAFETY: a window of this thread, or none any more, which Windows answers with nothing; `icon` lives while the
        // window holds it, which the fields above see to.
        let answer = unsafe {
            SendMessageW(
                self.window,
                message,
                Some(WPARAM(which as usize)),
                Some(LPARAM(icon.0 as isize)),
            )
        };
        HICON(answer.0 as *mut _)
    }

    /// The icons that are the window's now: the day's, or its own. None while it has not both: a title bar without a small
    /// icon is drawn from the big one, and would move with it.
    fn own(&mut self) -> Option<(HICON, HICON)> {
        if self.plain.is_none() {
            let (big, small) = (self.get(Which::Big), self.get(Which::Small));
            if big.is_invalid() || small.is_invalid() {
                return None;
            }
            self.plain = Some((big, small));
        }
        match &self.day {
            Some((big, small)) => Some((big.0, small.0)),
            None => self.plain,
        }
    }

    /// How large the window's own big icon is: the size a frame has to be.
    pub fn size(&mut self) -> Option<u32> {
        self.own()?;
        width(self.plain?.0)
    }

    /// Keep the title bar at the size of its installed icon on a change of day.
    pub fn small_size(&mut self) -> Option<u32> {
        self.own()?;
        width(self.plain?.1)
    }

    /// The window's icons are `icons`, big and small, from now on (a special day's), or its plain ones again.
    pub fn dress(&mut self, icons: Option<(Icon, Icon)>) -> bool {
        if self.own().is_none() {
            return false;
        }
        let worn = std::mem::replace(&mut self.day, icons);
        let Some((big, small)) = self.own() else {
            return false;
        };
        self.send(WM_SETICON, Which::Big, big);
        self.send(WM_SETICON, Which::Small, small);
        // Only now the window has let go of what it wore.
        (self.frame, self.twin, self.key) = (None, None, None);
        drop(worn);
        true
    }

    /// Shows what the caller calls `key`: nought is the window's own icon, and any other is made by `make`. What shows
    /// already is not made again. False where there is nothing to show it on, or it could not be made: then what showed
    /// still does.
    pub fn show(&mut self, key: u64, make: impl FnOnce() -> Option<Icon>) -> bool {
        let Some((own, _)) = self.own() else {
            return false;
        };
        let big = self.get(Which::Big);
        let shown = self.frame.as_ref().map_or(own, |frame| frame.0);
        if self.key == Some(key) && big == shown {
            return true;
        }
        if key == 0 && big == own {
            (self.frame, self.key) = (None, Some(0));
            return true;
        }
        let next = if key == 0 {
            None
        } else {
            let Some(icon) = make() else {
                return false;
            };
            Some(icon)
        };
        let icon = next.as_ref().map_or(own, |icon| icon.0);
        self.send(WM_SETICON, Which::Big, icon);
        self.look_again();
        // The window holds the next one: what it held goes.
        (self.frame, self.key) = (next, Some(key));
        true
    }

    /// Sets the small icon again, with the other of its two handles.
    fn look_again(&mut self) {
        let Some((_, own)) = self.own() else {
            return;
        };
        if self.twin.is_none() {
            self.twin = Icon::copy(own);
        }
        let Some(twin) = self.twin.as_ref().map(|twin| twin.0) else {
            return;
        };
        let now = self.get(Which::Small);
        let next = if now == twin { own } else { twin };
        self.send(WM_SETICON, Which::Small, next);
    }
}

impl Drop for Button {
    /// The window gets its own icons back where one of ours is on show.
    fn drop(&mut self) {
        let Some((big, small)) = self.plain else {
            return;
        };
        let ours = |shown: HICON, own: HICON| !shown.is_invalid() && shown != own;
        if ours(self.get(Which::Big), big) {
            self.send(WM_SETICON, Which::Big, big);
        }
        if ours(self.get(Which::Small), small) {
            self.send(WM_SETICON, Which::Small, small);
        }
    }
}

#[cfg(test)]
#[path = "taskbar/tests.rs"]
mod tests;
