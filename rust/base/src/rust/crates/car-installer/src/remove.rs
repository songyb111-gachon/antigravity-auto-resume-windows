//! SettingsRemove. Only the installation's own kept script may be run.
//! The first instance copies the Dashboard away so Windows can remove it.
use crate::{
    Flow, Mode, NOT_STARTED, carrier::Output, folder::Folder, live, look, runner::Delivery,
    window::Window,
};
use car_platform::{
    pwsh,
    spawn::{Spawn, SpawnError, Stream, SystemStarter},
    ui::installer,
};
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
};

const PREFIX: &str = car_brand::names::UNINSTALL_TEMP;
const NOT_OURS: &str = concat!(
    car_brand::product_text!(name),
    " cannot be removed from here: this is not its installation's own uninstaller."
);
const SCRIPT: &str = r"uninstall\install.ps1";
const HOME: &str = car_brand::names::ENV_PLUGIN_HOME;
const TIDY: &str = concat!(
    concat!(
        "$p = [int]$env:",
        car_brand::product_text!(env_codex_ar_uninstall_pid),
        "; try { Wait-Process -Id $p -Timeout 120 -ErrorAction Stop } catch { }; "
    ),
    concat!(
        "$f = $env:",
        car_brand::product_text!(env_codex_ar_uninstall_folder),
        "; $t = [IO.Path]::GetTempPath().TrimEnd('\\'); "
    ),
    concat!(
        "if ((Split-Path -Leaf $f) -like '",
        car_brand::product_text!(uninstall_temp),
        "*' -and (Split-Path -Parent $f) -eq $t) "
    ),
    "{ Remove-Item -LiteralPath $f -Recurse -Force -ErrorAction SilentlyContinue }"
);

fn same(a: &Path, b: &Path) -> bool {
    let (Ok(a), Ok(b)) = (a.canonicalize(), b.canonicalize()) else {
        return false;
    };
    a == b
}
fn kept(home: &Path, given: &Path) -> Option<PathBuf> {
    let script = home.join(SCRIPT);
    (home.is_absolute()
        && look::ordinary(given, true)
        && same(given, &script)
        && look::ordinary(&home.join("uninstall"), false)
        && look::ordinary(&script, true))
    .then_some(script)
}
fn ours(folder: &Path, temp: &Path) -> bool {
    copy_folder(folder, temp).is_some()
}
fn copy_folder(folder: &Path, temp: &Path) -> Option<PathBuf> {
    if !look::ordinary(folder, false) || !same(folder.parent()?, temp) {
        return None;
    }
    // Expand an 8.3 leaf, but give Windows PowerShell its own TEMP spelling.
    let full = folder.canonicalize().ok()?;
    let name = full.file_name()?.to_str()?;
    let path = temp.join(name);
    (name.get(..PREFIX.len())?.eq_ignore_ascii_case(PREFIX) && same(&path, folder)).then_some(path)
}
fn copied_script(parent: i32, beside: &Path, temp: &Path, home: &Path) -> Option<PathBuf> {
    if parent < 0 || !ours(beside, temp) {
        return None;
    }
    kept(home, &home.join(SCRIPT))
}

fn copy(
    exe: &Path,
    home: &Path,
    temp: &Path,
    launch: impl FnOnce(&Spawn) -> io::Result<()>,
) -> io::Result<()> {
    let name = format!(
        "{PREFIX}{}",
        car_platform::random::token_hex(8).map_err(|_| io::ErrorKind::Other)?
    );
    let mut folder = Folder::fresh(temp, &name).map_err(io::Error::other)?;
    let path = folder
        .path
        .join(exe.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    io::copy(&mut fs::File::open(exe)?, &mut fs::File::create_new(&path)?)?;
    let start = Spawn::new([
        path.to_string_lossy().as_ref(),
        "--uninstall-from",
        home.to_string_lossy().as_ref(),
        &std::process::id().to_string(),
    ])
    .with_program_quoted()
    .with_cwd(&folder.path);
    launch(&start)?;
    folder.leave();
    Ok(())
}
fn powershell<const N: usize>(
    temp: &Path,
    run: pwsh::Run<'_>,
    vars: [(&str, OsString); N],
) -> io::Result<Spawn> {
    let exe =
        car_platform::setup::system_directory()?.join(r"WindowsPowerShell\v1.0\powershell.exe");
    let cmd = pwsh::argv(
        exe.to_str().ok_or(io::ErrorKind::InvalidInput)?,
        pwsh::Switches {
            no_logo: true,
            non_interactive: true,
        },
        run,
    );
    let mut env: Vec<_> = std::env::vars_os()
        .filter(|(name, _)| !vars.iter().any(|(k, _)| name.eq_ignore_ascii_case(k)))
        .collect();
    env.extend(vars.map(|(k, v)| (k.into(), v)));
    Ok(Spawn::new(cmd)
        .with_program_quoted()
        .with_cwd(temp)
        .with_env(env))
}
fn cleanup(folder: &Path, temp: &Path) -> Option<Spawn> {
    let folder = copy_folder(folder, temp)?;
    powershell(
        temp,
        pwsh::Run::Command(TIDY),
        [
            (
                car_brand::names::ENV_CODEX_AR_UNINSTALL_PID,
                std::process::id().to_string().into(),
            ),
            (
                car_brand::names::ENV_CODEX_AR_UNINSTALL_FOLDER,
                folder.into(),
            ),
        ],
    )
    .ok()
}
/// The kept script's uninstall, for the installation at `home` and no other.
fn plan(home: &Path, script: &Path, flow: &Flow) -> io::Result<Spawn> {
    let args = flow.switches(&[]);
    let words = args.iter().map(String::as_str).collect::<Vec<_>>();
    let script = script.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    powershell(
        &std::env::temp_dir(),
        pwsh::Run::File(script, &words),
        [
            (HOME, home.into()),
            (crate::progress::VARIABLE, "1".into()),
            (
                crate::install::CONFIRM,
                flow.confirmation().unwrap_or_default().into(),
            ),
        ],
    )
}
fn uninstall(home: &Path, script: &Path, flow: &Flow, updates: &live::Updates) -> i32 {
    let plan = match plan(home, script, flow) {
        Ok(plan) => plan,
        Err(error) => {
            updates.line(&crate::lines::windows(&error));
            return NOT_STARTED;
        }
    };
    let mut hear = |d: Delivery| updates.tell(d);
    let mut out = Output::hearing(&mut hear);
    crate::install::uninstall(
        &plan.with_streams(Stream::Null, Stream::Piped, Stream::Piped),
        &mut out,
    )
}
fn window(home: &Path) -> Window {
    observed_window(home, look::shortcut)
}
pub(crate) fn observed_window(home: &Path, observe: impl FnOnce(&Path) -> bool) -> Window {
    let app = home.join(car_brand::names::APP_DIR);
    let mut facts = look::facts(home, look::edition(&app), look::version(&app));
    facts.installed = None;
    facts.shortcut = observe(home);
    Window::new(
        Flow::new(Mode::Uninstall, facts),
        look::Look::read(home).words(false),
    )
}
fn refusal(mut w: Window, where_: &str) -> Window {
    w.page = crate::Page::Finish;
    w.code = Some(NOT_STARTED);
    w.log = NOT_OURS.into();
    if !where_.is_empty() {
        w.log.push('\n');
        w.log.push_str(where_)
    }
    w.focus = Some(crate::window::Action::Forward);
    w
}
fn refuse(home: &Path, where_: &str) -> i32 {
    let w = refusal(window(home), where_);
    let _ = live::present(w, |_, _| NOT_STARTED);
    1
}

/// `--uninstall` or `--uninstall-from` with words it is never given.
pub fn refused() -> i32 {
    match std::env::current_exe() {
        Ok(exe) => refuse(exe.parent().unwrap_or(Path::new("")), ""),
        Err(_) => 1,
    }
}

/// What the entry does to the PC. A test's only writes it down.
trait Acts {
    fn refuse(&mut self, home: &Path, where_: &str) -> i32;
    fn start(&mut self, copy: &Spawn) -> io::Result<()>;
    fn wait(&mut self, parent: u32);
    /// The window's code, or nothing where it was closed before its run.
    fn show(&mut self, home: &Path, script: &Path) -> io::Result<Option<i32>>;
    fn tidy(&mut self, folder: &Path, temp: &Path);
}
fn start_copy(
    plan: &Spawn,
    launch: impl FnOnce(&Spawn) -> io::Result<u32>,
    grant: impl FnOnce(u32),
) -> io::Result<()> {
    let pid = launch(plan)?;
    grant(pid);
    Ok(())
}
struct Windows;
impl Acts for Windows {
    fn refuse(&mut self, home: &Path, where_: &str) -> i32 {
        refuse(home, where_)
    }
    fn start(&mut self, copy: &Spawn) -> io::Result<()> {
        start_copy(
            copy,
            |plan| {
                SystemStarter
                    .launch(plan)
                    .map(|child| child.id())
                    .map_err(|e| match e {
                        SpawnError::Os(e) => e,
                        other => io::Error::other(other),
                    })
            },
            installer::allow_foreground,
        )
    }
    fn wait(&mut self, parent: u32) {
        car_platform::setup::wait_parent(parent)
    }
    fn show(&mut self, home: &Path, script: &Path) -> io::Result<Option<i32>> {
        let w = window(home);
        let (home, script) = (home.to_owned(), script.to_owned());
        live::repeatable(w, move |flow, updates| {
            uninstall(&home, &script, &flow, updates)
        })
        .map(|end| end.code)
        .map_err(|e| io::Error::other(e.to_string()))
    }
    fn tidy(&mut self, folder: &Path, temp: &Path) {
        if let Some(plan) = cleanup(folder, temp) {
            let _ = SystemStarter.launch(&plan);
        }
    }
}

/// The parsed --uninstall (script) or --uninstall-from (home, parent) entry.
pub fn run(named: &str, parent: Option<i32>) -> i32 {
    match std::env::current_exe() {
        Ok(exe) => entry(
            &exe,
            named,
            parent,
            &car_platform::setup::temp(),
            &mut Windows,
        ),
        Err(_) => 1,
    }
}
fn entry(exe: &Path, named: &str, parent: Option<i32>, temp: &Path, pc: &mut dyn Acts) -> i32 {
    let Some(beside) = exe.parent() else { return 1 };
    let Some(parent) = parent else {
        if kept(beside, Path::new(named)).is_none() {
            return pc.refuse(beside, named);
        }
        return match copy(exe, beside, temp, |spawn| pc.start(spawn)) {
            Ok(()) => 0,
            Err(e) => pc.refuse(beside, &crate::lines::windows(&e)),
        };
    };
    let home = PathBuf::from(named);
    let Some(script) = copied_script(parent, beside, temp, &home) else {
        return pc.refuse(&home, named);
    };
    pc.wait(parent as u32);
    let code = pc.show(&home, &script);
    pc.tidy(beside, temp);
    code.map_or(1, |code| code.unwrap_or(0))
}

#[cfg(test)]
mod tests;
