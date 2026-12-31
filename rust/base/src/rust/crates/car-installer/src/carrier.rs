//! Setup.cs orchestration. Verification precedes both the UI and the ZIP reader.
use crate::{archive::Verified, folder::Folder, runner::Delivery};
use car_platform::{console, setup};
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    time::Duration,
};

pub const UNGUARDED: i32 = 40;
pub const CONFIGURED: i32 = 41;
pub const ARGUMENTS: i32 = 42;
pub const DAMAGED: i32 = 43;
pub const NO_FOLDER: i32 = 44;
pub const NOT_UNPACKED: i32 = 45;
pub const NOT_STARTED: i32 = 46;
pub(crate) const REFUSED: &str = "This setup program stops here: it passes on to Install.cmd only switches and plain words - letters, digits and hyphens, such as -SkipStartup - and was given something else.";
const BAD_DIGEST: &str = "This setup program stops here: the archive it carries is not the one it was built with (its SHA-256 differs). The file is damaged - download it again.";
pub(crate) fn unreadable() -> String {
    format!(
        "the archive could not be read ({}).",
        io::Error::from(io::ErrorKind::InvalidData)
    )
}
const NO_DLLS: &str = "This setup program stops here: Windows did not let it load DLLs from the System32 folder alone, and then a DLL in the folder it is in, such as Downloads, could run in Windows' place. Windows 10 and 11 let it.";

pub(crate) fn home() -> PathBuf {
    crate::home_from(
        &std::env::var(car_brand::names::ENV_PLUGIN_HOME).unwrap_or_default(),
        &std::env::var("USERPROFILE").unwrap_or_default(),
    )
}

fn console_write(err: bool, data: &[u8]) {
    let _ = if err {
        io::stderr().write_all(data)
    } else {
        io::stdout().write_all(data)
    };
}

pub(crate) struct Output<'a> {
    send: &'a dyn Fn(bool, &[u8]),
    hear: Option<&'a mut dyn FnMut(Delivery)>,
    log: Option<File>,
    pub confirmation: Option<String>,
}
impl<'a> Output<'a> {
    pub fn silent(send: &'a dyn Fn(bool, &[u8])) -> Self {
        Self {
            send,
            hear: None,
            log: None,
            confirmation: None,
        }
    }
    pub fn hearing(hear: &'a mut dyn FnMut(Delivery)) -> Self {
        Self {
            hear: Some(hear),
            ..Self::silent(&console_write)
        }
    }
    pub fn window(&self) -> bool {
        self.hear.is_some()
    }
    pub fn raw(&self, err: bool, data: &[u8]) {
        (self.send)(err, data);
    }
    pub fn line(&mut self, line: &str) {
        if let Some(hear) = self.hear.as_mut() {
            hear(Delivery::Line(line.into()));
            self.keep(line);
        } else {
            self.raw(false, &console::error_line(line))
        }
    }
    fn keep(&mut self, line: &str) {
        if crate::progress::counted(line).is_none()
            && let Some(log) = self.log.as_mut()
            && write!(log, "{line}\r\n").is_err()
        {
            self.log = None
        }
    }
    pub fn stop(&mut self, code: i32, message: &str) -> i32 {
        if self.window() {
            self.line(message)
        } else {
            self.raw(true, &console::error_line(message))
        }
        code
    }
    fn ended(&mut self, code: i32) {
        if code == crate::STILL_RUNNING {
            self.keep("The installer was still running when the window stopped waiting for it.")
        } else {
            self.keep(&format!("The installer ended with code {code}."))
        }
    }
}

#[derive(Debug, PartialEq)]
enum Route {
    Silent,
    Window,
    Modules,
    Into(String),
}

#[derive(Debug, PartialEq)]
enum Stop {
    Tell,
    Enter,
    Return,
}
fn on_stop(route: Option<&Route>, consoles: impl FnOnce() -> u32) -> Stop {
    if !matches!(route, Some(Route::Window)) {
        return Stop::Return;
    }
    match consoles() {
        0 => Stop::Tell,
        1 => Stop::Enter,
        _ => Stop::Return,
    }
}

fn name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.starts_with('-')
        && s.bytes().all(|b| b == b'-' || b.is_ascii_alphanumeric())
}

fn route(args: &[String]) -> Option<Route> {
    match args {
        [s] if s == "--loaded-modules" => return Some(Route::Modules),
        [s, n] if s == "--unpack-into" && name(n) => return Some(Route::Into(n.clone())),
        _ => {}
    }
    if !args.iter().all(|s| name(s.strip_prefix('-').unwrap_or(s))) {
        return None;
    }
    if args.iter().any(|s| s.eq_ignore_ascii_case("-Silent")) {
        return Some(Route::Silent);
    }
    // An unknown word must never open a window. Silent runs still pass the
    // entire plain word list through to Install.cmd as Passed.Acceptable did.
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.to_ascii_lowercase().as_str() {
            "-skipstartup"
            | "-uninstall"
            | "-purge"
            | "-alloweditionchange"
            | "-deletesavedaccounts"
            | "-desktopshortcut"
            | "-nodesktopshortcut" => {}
            "-pluginname" | "-marketplacename" if it.next().is_some_and(|s| name(s)) => {}
            _ => return None,
        }
    }
    Some(Route::Window)
}

#[derive(Clone, Copy)]
pub struct Carried<'a> {
    pub name: &'a str,
    pub bytes: Verified<'a>,
}
fn fresh_log(temp: &Path) -> Option<File> {
    OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .share_mode(5)
        .custom_flags(0x00200000)
        .open(temp.join(car_brand::names::SETUP_LOG))
        .ok()
}
impl Carried<'static> {
    fn embedded() -> Option<Self> {
        Some(Self {
            name: option_env!(car_brand::product_text!(env_car_setup_archive_name))?,
            bytes: Verified::check(
                setup::archive_resource()?,
                option_env!(car_brand::product_text!(env_car_setup_archive_length))?
                    .parse()
                    .ok()?,
                option_env!(car_brand::product_text!(env_car_setup_archive_sha256))?,
            )
            .ok()?,
        })
    }
    pub fn logged(
        &self,
        confirmation: Option<String>,
        args: &[String],
        hear: &mut dyn FnMut(Delivery),
    ) -> i32 {
        let temp = setup::temp();
        let log = fresh_log(&temp);
        let mut out = Output {
            confirmation,
            log,
            ..Output::hearing(hear)
        };
        let code = self.start(&temp, &Route::Window, args, &mut out);
        out.ended(code);
        code
    }
}

impl Carried<'_> {
    fn start(&self, temp: &Path, route: &Route, args: &[String], out: &mut Output<'_>) -> i32 {
        let name = if let Route::Into(name) = route {
            name.clone()
        } else {
            match car_platform::random::token_hex(8) {
                Ok(token) => format!(car_brand::product_text!(setup_temp), token = token),
                Err(_) => return out.stop(
                    NO_FOLDER,
                    &format!(
                        "This setup program stops here: {} could not be made (Windows error 0).",
                        temp.display()
                    ),
                ),
            }
        };
        self.extract(temp, &name, route, out, |path, out| {
            crate::install::install(path, args, out)
        })
    }

    fn extract(
        &self,
        temp: &Path,
        name: &str,
        route: &Route,
        out: &mut Output<'_>,
        install: impl FnOnce(&Path, &mut Output<'_>) -> i32,
    ) -> i32 {
        let mut folder = match Folder::fresh(temp, name) {
            Ok(f) => f,
            Err(reason) => return out.stop(NO_FOLDER, &reason),
        };
        let path = folder.path.display().to_string();
        let hook = matches!(route, Route::Into(_) | Route::Modules);
        if !hook {
            out.line(&format!(
                concat!(
                    car_brand::product_text!(name),
                    " setup: unpacking {} into {path}"
                ),
                self.name,
                path = path
            ))
        }
        let result = self
            .bytes
            .archive()
            .map_err(|_| unreadable())
            .and_then(|zip| {
                folder.unpack(&zip, |d, t| {
                    if let Some(hear) = out.hear.as_mut() {
                        hear(Delivery::Unpacked(d as f64 / t as f64))
                    }
                })
            });
        let code = if setup::closing() {
            NOT_STARTED
        } else if let Err(reason) = result {
            out.stop(
                NOT_UNPACKED,
                &format!("This setup program stops here: {reason}"),
            )
        } else if *route == Route::Modules {
            match setup::loaded_modules() {
                Ok(paths) => {
                    out.raw(false, modules_json(&paths).as_bytes());
                    0
                }
                Err(_) => NOT_STARTED,
            }
        } else if hook {
            0
        } else {
            install(&folder.path, out)
        };
        if code == crate::STILL_RUNNING {
            folder.leave();
            return code;
        }
        let mut removed = folder.remove();
        let mut retries = 0;
        while !removed
            && (out.window() && retries < 10
                || setup::closing() && setup::left() > Duration::from_millis(400))
        {
            std::thread::sleep(Duration::from_millis(if out.window() { 300 } else { 200 }));
            retries += 1;
            removed = folder.remove();
        }
        if !removed && !setup::closing() {
            out.line(&format!("The temporary folder {path} could not be removed completely. It holds only an unpacked copy of {}, and can be deleted.",self.name))
        }
        code
    }
}

fn modules_json(paths: &[String]) -> String {
    let mut out = String::from("[");
    for (i, path) in paths.iter().enumerate() {
        if i != 0 {
            out.push(',')
        }
        out.push('"');
        for c in path.chars() {
            match c {
                '"' | '\\' => {
                    out.push('\\');
                    out.push(c)
                }
                '\0'..='\u{1f}' => out.push_str(&format!("\\u{:04x}", c as u32)),
                _ => out.push(c),
            }
        }
        out.push('"');
    }
    out.push_str("]\n");
    out
}

fn config(exe: &Path) -> Option<String> {
    let mut path = exe.as_os_str().to_owned();
    path.push(".config");
    let file = Path::new(&path);
    file.is_file().then(|| {
        file.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    })
}

fn checked<'a>(
    guarded: bool,
    late: Result<(), String>,
    beside: impl FnOnce() -> Option<String>,
    route: Option<&Route>,
    read: impl FnOnce() -> Option<Carried<'a>>,
) -> Result<(&Route, Carried<'a>), (i32, String)> {
    if !guarded {
        return Err((UNGUARDED, NO_DLLS.into()));
    }
    if let Err(dll) = late {
        return Err((
            UNGUARDED,
            format!(
                "This setup program stops here: Windows did not load {dll} from the System32 folder, or the one there lacks something this program needs."
            ),
        ));
    }
    if let Some(config) = beside() {
        return Err((
            CONFIGURED,
            format!(
                "This setup program stops here: a file named {config} is beside it. .NET reads such a file as a program like this one starts, and this one never comes with one, so it may have been put there to change what runs. Delete that file, or move the setup program to a folder of its own."
            ),
        ));
    }
    let Some(route) = route else {
        return Err((ARGUMENTS, REFUSED.into()));
    };
    let Some(archive) = read() else {
        return Err((DAMAGED, BAD_DIGEST.into()));
    };
    Ok((route, archive))
}

pub(crate) fn take_marker(args: &mut Vec<String>) -> bool {
    let before = args.len();
    args.retain(|s| s != "--outside");
    before != args.len()
}
pub fn entry(
    guarded: bool,
    late: Result<(), String>,
    show: impl FnOnce(Carried<'static>, Vec<String>, bool) -> i32,
) -> i32 {
    let mut args = std::env::args_os()
        .skip(1)
        .map(|s| s.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let outside = take_marker(&mut args);
    let route = route(&args);
    let stop = |code, text: &str| {
        let _ = io::stderr().write_all(&console::error_line(text));
        match on_stop(route.as_ref(), setup::console_processes) {
            Stop::Tell => setup::tell(text),
            Stop::Enter => {
                let _ = io::stderr()
                    .write_all(&console::error_line("Press Enter to close this window."));
                let _ = io::stdin().read_line(&mut String::new());
            }
            Stop::Return => {}
        }
        code
    };
    let (route, archive) = match checked(
        guarded,
        late,
        || std::env::current_exe().ok().and_then(|exe| config(&exe)),
        route.as_ref(),
        Carried::embedded,
    ) {
        Ok(ready) => ready,
        Err((code, text)) => return stop(code, &text),
    };
    if *route == Route::Window {
        return show(archive, args, outside);
    }
    setup::watch();
    let code = archive.start(
        &setup::temp(),
        route,
        &args,
        &mut Output::silent(&console_write),
    );
    setup::cleaned();
    code
}

#[cfg(test)]
pub(crate) mod fixture;
#[cfg(test)]
mod tests;
