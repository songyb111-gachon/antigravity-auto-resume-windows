//! What stands in for Explorer's taskbar on a desktop that has none: a window of its class, which `Shell_NotifyIconW` looks
//! for on the caller's own desktop and tells of every icon. So the product's icon is added, changed and removed by
//! Windows' own code, and nobody's notification area ever has it.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Where the icon stands, on any screen: left, top, right, bottom.
pub const ICON: [i32; 4] = [600, 560, 624, 584];
/// How often the shell was told of each: added, changed, removed, asked for the focus, told its version.
static TOLD: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
/// The next word about an icon is refused, as a busy Explorer refuses it.
static BUSY: AtomicBool = AtomicBool::new(false);

/// `WM_COPYDATA` to the taskbar: 1 tells of an icon, 3 asks where one is. Both begin with a number of the shell's own and
/// then what is asked for.
fn answer(data: &COPYDATASTRUCT) -> isize {
    if data.lpData.is_null() || data.cbData < 8 {
        return 0;
    }
    // SAFETY: Windows hands the receiver a copy of at least the size said.
    let what = unsafe { data.lpData.cast::<u32>().add(1).read_unaligned() };
    let both = |x: i32, y: i32| (y as isize) << 16 | x as isize & 0xffff;
    match (data.dwData, what) {
        (1, _) if BUSY.swap(false, Ordering::AcqRel) => 0,
        (1, _) => {
            if let Some(count) = TOLD.get(what as usize) {
                count.fetch_add(1, Ordering::Relaxed);
            }
            1
        }
        (3, 1) => both(ICON[0], ICON[1]),
        (3, 2) => both(ICON[2], ICON[3]),
        _ => 0,
    }
}
unsafe extern "system" fn receive(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ours = car_machine::caught::catch(|| match message {
        // SAFETY: what a WM_COPYDATA points at lives until it is answered.
        WM_COPYDATA => Some(answer(unsafe { &*(l.0 as *const COPYDATASTRUCT) })),
        WM_CLOSE => {
            // SAFETY: this thread's own window and loop.
            unsafe {
                let _ = DestroyWindow(window);
                PostQuitMessage(0)
            };
            Some(0)
        }
        _ => None,
    });
    match ours {
        Ok(Some(answer)) => LRESULT(answer),
        // SAFETY: the message as it came.
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/// The window and its loop, until it is told to close.
fn stand(tell: mpsc::Sender<isize>) {
    // SAFETY: a class and a window of this thread's own, never shown; the loop ends as the window does.
    unsafe {
        let instance = GetModuleHandleW(None).expect("this program").into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(receive),
            hInstance: instance,
            lpszClassName: w!("Shell_TrayWnd"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class.lpszClassName,
            None,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
        .expect("a window that is never shown");
        tell.send(window.0 as isize).expect("who waits for it");
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

pub struct Explorer {
    window: isize,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Explorer {
    /// Only on a desktop [`super::proved`] has read.
    pub fn new() -> Explorer {
        super::proved();
        let (tell, made) = mpsc::channel();
        let thread = car_machine::stack::spawn_deep(move || {
            // What went wrong has been printed, and whoever waits for the window hears that none comes.
            let _ = car_machine::caught::catch(|| stand(tell));
        });
        Explorer {
            window: made.recv().expect("the window"),
            thread: Some(thread),
        }
    }
    /// Refuses the next word about an icon.
    pub fn refuses(&self) {
        BUSY.store(true, Ordering::Release);
    }
    /// Whether that one has come.
    pub fn refused(&self) -> bool {
        !BUSY.load(Ordering::Acquire)
    }
    /// Added, changed, removed, asked for the focus, told its version: how often each.
    pub fn told(&self) -> [u32; 5] {
        std::array::from_fn(|at| TOLD[at].load(Ordering::Relaxed))
    }
}
impl Default for Explorer {
    fn default() -> Self {
        Self::new()
    }
}
impl Drop for Explorer {
    fn drop(&mut self) {
        super::post(self.window, WM_CLOSE, 0, 0);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
