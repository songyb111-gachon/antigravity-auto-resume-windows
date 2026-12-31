//! System choices read before a Dashboard is shown. The calling thread owns
//! its STA and the window. No persistent taskbar or registration changes.
use super::{Colour, Drawn, Pixels, access::Access, frame::Room, window::Window};
use std::rc::Rc;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW,
    COLOR_WINDOWFRAME, COLOR_WINDOWTEXT, GetSysColor,
};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, MB_ICONERROR, MB_OK, MessageBoxW, SPI_GETCLIENTAREAANIMATION,
    SystemParametersInfoW, WM_DESTROY, WM_GETOBJECT,
};
use windows::core::{BOOL, HSTRING};

/// The calendar date on this desktop, for the window's day colours.
pub fn today() -> (i64, i64, i64) {
    #[cfg(feature = "repeat-probe")]
    if let Some(look) = super::elsewhere::look() {
        return look.day;
    }
    // SAFETY: returns the caller's local time by value.
    let time = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (time.wYear.into(), time.wMonth.into(), time.wDay.into())
}

/// The time a countdown or an age is reckoned from, in seconds since 1970.
pub fn seconds() -> f64 {
    #[cfg(feature = "repeat-probe")]
    if let Some(held) = super::elsewhere::time() {
        return held;
    }
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

pub fn pointer() -> Pixels {
    #[cfg(feature = "repeat-probe")]
    if let Some(look) = super::elsewhere::look() {
        return Pixels::new(look.pointer.0, look.pointer.1, 1, 1);
    }
    let mut point = POINT::default();
    // SAFETY: stack storage for one screen coordinate.
    let _ = unsafe { GetCursorPos(&mut point) };
    Pixels::new(point.x, point.y, 1, 1)
}

pub fn animations() -> bool {
    #[cfg(feature = "repeat-probe")]
    if super::elsewhere::look().is_some() {
        return true;
    }
    let mut enabled = BOOL(1);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL.
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            Default::default(),
        )
    };
    enabled.as_bool()
}

/// Window, text, frame, control, grey text, selection and selected text.
pub fn contrast() -> Option<[Colour; 7]> {
    Room::now(true).contrast.then(|| {
        [
            COLOR_WINDOW,
            COLOR_WINDOWTEXT,
            COLOR_WINDOWFRAME,
            COLOR_BTNFACE,
            COLOR_GRAYTEXT,
            COLOR_HIGHLIGHT,
            COLOR_HIGHLIGHTTEXT,
        ]
        .map(|index| {
            // SAFETY: a system colour index, no pointer or ownership.
            let [r, g, b, _] = unsafe { GetSysColor(index) }.to_le_bytes();
            Colour::rgb(r, g, b)
        })
    })
}

pub fn identify(name: &str) {
    // SAFETY: the shell copies this string during the call.
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(name)) };
}

pub fn error(title: &str, body: &str) {
    // SAFETY: both strings are held across this synchronous call.
    let _ = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(body),
            &HSTRING::from(title),
            MB_OK | MB_ICONERROR,
        )
    };
}

/// Connect the existing UIA provider without exposing the raw window procedure.
pub fn listen(
    window: &Window,
    locale: &str,
    answer: impl Fn(&Access, usize, isize) -> Option<isize> + 'static,
) -> Drawn<Rc<Access>> {
    let access = Rc::new(Access::new(window.number(), super::r#loop::RING, locale)?);
    let held = access.clone();
    window.answer_with(Box::new(move |msg, w, l| {
        if msg == WM_DESTROY {
            held.close();
        }
        if msg == WM_GETOBJECT {
            answer(&held, w.0, l.0)
        } else {
            None
        }
    }));
    Ok(access)
}

/// HostApp.ShellRun. Only relaunch this process's own window executable,
/// once, via the desktop's Shell object. Never start an arbitrary program.
pub fn outside(arguments: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let Some(dir) = exe.parent().and_then(|p| p.to_str()) else {
        return false;
    };
    let Some(path) = exe.to_str() else {
        return false;
    };
    if !(arguments == "--outside" || arguments.ends_with(" --outside"))
        || crate::realworld::launch_refused(&[path.into(), arguments.into()])
    {
        return false;
    }
    outside_result(shell(path, arguments, dir), || {
        wmi(path, arguments, dir).unwrap_or(false)
    })
}

// Only failure to obtain the desktop can choose another launcher. Once the
// Shell has heard the request, its answer stands, including any refusal.
fn outside_result(desktop: windows::core::Result<bool>, fallback: impl FnOnce() -> bool) -> bool {
    use windows::Win32::Foundation::{
        E_ACCESSDENIED, ERROR_ACCESS_DISABLED_BY_POLICY, ERROR_CANCELLED,
    };
    match desktop {
        Ok(answer) => answer,
        Err(error)
            if [
                E_ACCESSDENIED,
                ERROR_ACCESS_DISABLED_BY_POLICY.to_hresult(),
                ERROR_CANCELLED.to_hresult(),
            ]
            .contains(&error.code()) =>
        {
            false
        }
        Err(_) => fallback(),
    }
}

// HostApp.WmiRun, only for the local window when the desktop Shell is unavailable.
fn wmi(path: &str, args: &str, dir: &str) -> windows::core::Result<bool> {
    use windows::Win32::System::{
        Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
        Variant::VARIANT,
        Wmi::{IWbemLocator, WBEM_FLAG_RETURN_WBEM_COMPLETE, WbemLocator},
    };
    use windows::core::{BSTR, Error, IUnknown, Interface, w};
    let _apartment = super::Apartment::enter()
        .map_err(|e| Error::from_hresult(windows::core::HRESULT(e.code)))?;
    let line = format!("{} {args}", crate::cmdline::quote_argument(path));
    let empty = BSTR::new();
    let flags = WBEM_FLAG_RETURN_WBEM_COMPLETE;
    // SAFETY: COM objects never leave this apartment. Each synchronous call
    // borrows its arguments and writes into a separate, initialized out slot.
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let services = locator.ConnectServer(
            &BSTR::from(r"ROOT\CIMV2"),
            &empty,
            &empty,
            &empty,
            0,
            &empty,
            None,
        )?;
        let process = BSTR::from("Win32_Process");
        let mut class = None;
        services.GetObject(&process, flags, None, Some(&mut class), None)?;
        let mut signature = None;
        let mut output = None;
        class
            .ok_or_else(Error::empty)?
            .GetMethod(w!("Create"), 0, &mut signature, &mut output)?;
        let input = signature.ok_or_else(Error::empty)?.SpawnInstance(0)?;
        let mut startup = None;
        services.GetObject(
            &BSTR::from("Win32_ProcessStartup"),
            flags,
            None,
            Some(&mut startup),
            None,
        )?;
        let show = startup.ok_or_else(Error::empty)?.SpawnInstance(0)?;
        show.Put(w!("ShowWindow"), 0, &VARIANT::from(1i32), 0)?;
        input.Put(w!("CommandLine"), 0, &VARIANT::from(line.as_str()), 0)?;
        input.Put(w!("CurrentDirectory"), 0, &VARIANT::from(dir), 0)?;
        input.Put(
            w!("ProcessStartupInformation"),
            0,
            &VARIANT::from(show.cast::<IUnknown>()?),
            0,
        )?;
        let mut result = None;
        services.ExecMethod(
            &process,
            &BSTR::from("Create"),
            flags,
            None,
            &input,
            Some(&mut result),
            None,
        )?;
        let result = result.ok_or_else(Error::empty)?;
        let mut status = VARIANT::default();
        let mut pid = VARIANT::default();
        result.Get(w!("ReturnValue"), 0, &mut status, None, None)?;
        result.Get(w!("ProcessId"), 0, &mut pid, None, None)?;
        Ok(i32::try_from(&status)? == 0 && i32::try_from(&pid)? > 0)
    }
}

#[test]
fn only_an_explicit_return_from_the_host_is_eligible() {
    assert!(!outside("--page=history"));
    assert!(!outside("--page=history--outside"));
}

#[test]
fn a_refusal_is_final() {
    use windows::Win32::Foundation::{E_ACCESSDENIED, E_NOINTERFACE};
    let never = || panic!("the request must end here");
    assert!(!outside_result(Err(E_ACCESSDENIED.into()), never));
    assert!(!outside_result(Ok(false), never));
    assert!(outside_result(Ok(true), never));
    assert!(outside_result(Err(E_NOINTERFACE.into()), || true));
}

pub(super) fn shell(path: &str, args: &str, dir: &str) -> windows::core::Result<bool> {
    use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance, IServiceProvider};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{
        CSIDL_DESKTOP, IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows,
        SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
    };
    use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    use windows::core::{BSTR, Interface};
    let _apartment = super::Apartment::enter()
        .map_err(|e| windows::core::Error::from_hresult(windows::core::HRESULT(e.code)))?;
    // SAFETY: all COM objects and VARIANTs stay in this apartment. Each result
    // is checked before use and all strings live until ShellExecute returns.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
        let mut hwnd = 0;
        let desktop = windows.FindWindowSW(
            &VARIANT::from(CSIDL_DESKTOP as i32),
            &VARIANT::default(),
            SWC_DESKTOP,
            &mut hwnd,
            SWFO_NEEDDISPATCH,
        )?;
        let browser: IShellBrowser = desktop
            .cast::<IServiceProvider>()?
            .QueryService(&SID_STopLevelBrowser)?;
        let folder: IShellFolderViewDual = browser
            .QueryActiveShellView()?
            .GetItemObject(SVGIO_BACKGROUND)?;
        let app = folder.Application()?.cast::<IShellDispatch2>()?;
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        Ok(app
            .ShellExecute(
                &BSTR::from(path),
                &VARIANT::from(args),
                &VARIANT::from(dir),
                &VARIANT::from("open"),
                &VARIANT::from(1i32),
            )
            .is_ok())
    }
}

mod picker;
pub use picker::{Native, Picked};
