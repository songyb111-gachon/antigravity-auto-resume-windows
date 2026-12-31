//! Explorer's placement setting distinguishes an icon in overflow from
//! one that has a rectangle on the taskbar. Never write those settings.
use crate::{
    paths::{normcase, normpath},
    registry::{KEY_READ, Open, RegError, Registry, Root::CurrentUser, Value, WinRegistry},
};
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::{
            Com::{CLSIDFromString, CoTaskMemFree},
            Registry::RegEnumKeyExW,
        },
        UI::{
            Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath},
            WindowsAndMessaging::{FindWindowExW, IsWindowVisible},
        },
    },
    core::{HSTRING, PWSTR, w},
};

const SETTINGS: &str = r"Control Panel\NotifyIconSettings";
const NOTIFY: &str =
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\TrayNotify";

fn names(reg: &WinRegistry) -> Option<Vec<String>> {
    let key = Open::read(reg, CurrentUser, SETTINGS, KEY_READ).ok()?;
    let mut entries = Vec::new();
    for index in 0..u32::MAX {
        let mut name = [0; 256];
        let mut count = name.len() as u32;
        // SAFETY: key remains open, count is in UTF-16 units, all optional
        // outputs are null.
        match unsafe {
            RegEnumKeyExW(
                reg.handle(key.id),
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut count,
                None,
                None,
                None,
                None,
            )
        } {
            ERROR_NO_MORE_ITEMS => break,
            ERROR_SUCCESS => entries.push(String::from_utf16_lossy(&name[..count as usize])),
            _ => return None,
        }
    }
    Some(entries)
}

fn folder(id: &str) -> Option<String> {
    // SAFETY: system-allocated, terminated path freed with the COM allocator.
    unsafe {
        let guid = CLSIDFromString(&HSTRING::from(id)).ok()?;
        let p = SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None).ok()?;
        let name = p.to_string().ok();
        CoTaskMemFree(Some(p.0.cast()));
        name
    }
}
fn ours(exe: &str, path: &str) -> bool {
    let expanded;
    let path = if path.starts_with('{')
        && let Some((guid, rest)) = path.split_once('}')
    {
        let Some(base) = folder(&format!("{guid}}}")) else {
            return false;
        };
        expanded = base + rest;
        expanded.as_str()
    } else {
        path
    };
    normcase(&normpath(path)) == exe
}
fn read(reg: &dyn Registry, path: &str, name: &str) -> Option<Option<Value>> {
    match Open::read(reg, CurrentUser, path, KEY_READ).and_then(|key| key.query(name)) {
        Ok((v, _)) => Some(Some(v)),
        Err(RegError::NotFound) => Some(None),
        _ => None,
    }
}

#[derive(Default)]
pub struct Placement {
    last: Option<Instant>,
    entries: Vec<String>,
}
impl Placement {
    /// WindowJob supplies the shell's keys, time and already expanded
    /// executable names. Never resolve a fixture's known folder on this PC.
    pub fn recorded(
        &mut self,
        reg: &crate::registry::FakeRegistry,
        entries: Option<Vec<String>>,
        exe: &str,
        now: Instant,
    ) -> Option<bool> {
        for name in entries.iter().flatten() {
            let key = format!(r"{SETTINGS}\{name}");
            if matches!(read(reg,&key,"ExecutablePath"),Some(Some(Value::Str(s))) if s.starts_with('{'))
            {
                return None;
            }
        }
        self.overflowed(reg, || entries, exe, now)
    }
    pub const SETTINGS_KEY: &'static str = SETTINGS;
    pub const NOTIFY_KEY: &'static str = NOTIFY;

    pub fn hidden(&mut self) -> bool {
        let reg = WinRegistry::current_user();
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        hidden(
            self.overflowed(&reg, || names(&reg), &exe.to_string_lossy(), Instant::now()),
            open,
        )
    }
    fn promoted(&self, reg: &dyn Registry) -> Option<bool> {
        let mut answer = None;
        for path in &self.entries {
            read(reg, path, "ExecutablePath")??;
            let promoted = match read(reg, path, "IsPromoted")? {
                None | Some(Value::Int(0) | Value::Qword(0)) => false,
                Some(Value::Str(s)) => !s.is_empty(),
                Some(Value::Bytes(b)) => !b.is_empty(),
                _ => true,
            };
            answer = Some(promoted || answer.unwrap_or(false))
        }
        answer
    }
    fn overflowed(
        &mut self,
        reg: &dyn Registry,
        list: impl FnOnce() -> Option<Vec<String>>,
        exe: &str,
        now: Instant,
    ) -> Option<bool> {
        if matches!(
            read(reg, NOTIFY, "SystemTrayChevronVisibility")?,
            Some(Value::Int(0) | Value::Qword(0))
        ) {
            return Some(false);
        }
        if let Some(on) = self.promoted(reg) {
            return Some(!on);
        }
        if self
            .last
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(30))
        {
            return None;
        }
        self.last = Some(now);
        let exe = normcase(&normpath(exe));
        let mut entries = Vec::new();
        for name in list()? {
            let path = format!(r"{SETTINGS}\{name}");
            if read(reg, &path, "IconGuid")?.is_some()
                || !matches!(
                    read(reg, &path, "UID")?,
                    Some(Value::Int(1) | Value::Qword(1))
                )
            {
                continue;
            }
            if let Some(Value::Str(s)) = read(reg, &path, "ExecutablePath")?
                && ours(&exe, &s)
            {
                entries.push(path)
            }
        }
        self.entries = entries;
        self.promoted(reg).map(|on| !on)
    }
}
fn hidden(overflowed: Option<bool>, open: impl FnOnce() -> bool) -> bool {
    overflowed == Some(true) && !open()
}
fn visible(shown: bool, cloak: Option<u32>) -> bool {
    shown && cloak.unwrap_or(0) == 0
}
fn open() -> bool {
    for class in [
        w!("TopLevelWindowForOverflowXamlIsland"),
        w!("NotifyIconOverflowWindow"),
    ] {
        let mut after = None;
        for _ in 0..16 {
            // SAFETY: read only. The handle belongs to the shell. Disappearing
            // windows simply fail these checks. Cloak is a DWORD.
            unsafe {
                let Ok(hwnd) = FindWindowExW(None, after, class, None) else {
                    break;
                };
                after = Some(hwnd);
                let mut cloak = 0u32;
                if visible(
                    IsWindowVisible(hwnd).as_bool(),
                    DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloak).cast(), 4)
                        .ok()
                        .map(|_| cloak),
                ) {
                    return true;
                }
            }
        }
    }
    false
}
#[test]
fn uid_and_path_match_and_an_unknown_placement_is_cached_for_thirty_seconds() {
    use crate::registry::{FakeRegistry, TYPE_DWORD, TYPE_SZ};
    let reg = FakeRegistry::new();
    let mut p = Placement::default();
    let t = Instant::now();
    let image = "D:/ExampleUser/app/bin/example.exe";
    assert_eq!(p.overflowed(&reg, || Some(vec![]), image, t), None);
    assert_eq!(
        p.overflowed(&reg, || panic!(), image, t + Duration::from_secs(29)),
        None
    );
    reg.seed(
        CurrentUser,
        &format!(r"{SETTINGS}\7"),
        &[
            ("UID", Value::Int(1), TYPE_DWORD),
            ("ExecutablePath", Value::Str(image.to_uppercase()), TYPE_SZ),
        ],
    );
    assert_eq!(
        p.overflowed(
            &reg,
            || Some(vec!["7".into()]),
            image,
            t + Duration::from_secs(30)
        ),
        Some(true)
    );
    reg.seed(
        CurrentUser,
        NOTIFY,
        &[("SystemTrayChevronVisibility", Value::Int(0), TYPE_DWORD)],
    );
    assert_eq!(
        p.overflowed(&reg, || panic!(), image, t + Duration::from_secs(31)),
        Some(false)
    );
}

#[test]
fn ledger_overflow_flyout() {
    assert!(!hidden(None, || panic!()));
    assert!(!hidden(Some(false), || panic!()));
    for (shown, cloak, expected) in [
        (true, Some(0), false),
        (false, None, true),
        (true, Some(1), true),
        (true, None, false),
    ] {
        assert_eq!(hidden(Some(true), || visible(shown, cloak)), expected);
    }
}
