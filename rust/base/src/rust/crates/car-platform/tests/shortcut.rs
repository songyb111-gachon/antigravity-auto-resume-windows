//! Seat nolnk (v0.6.28-beta.2): the shortcuts car-platform makes and reads through the shell's COM interfaces are the
//! ones the reference's two PowerShell scripts made and read. The scripts stand in `shortcut_scripts/` as the tag has
//! them (the ids marked; tests/rustdiff/platform_registry_diffs.py holds them to the tag's); here both sides get the same inputs in a
//! scratch folder, and every property is read back equal, the answer codes are equal, and the bytes are compared.
//!
//! Nothing here names the Start Menu or the Desktop: every link is in the test's own folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use car_platform::pwsh;
use car_platform::shortcut::{
    self, Ask, Contents, NoAnswer, Shell, Shortcut, ShortcutError, SystemShell, within,
};
use car_platform::spawn::SystemStarter;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance,
    CoInitializeEx, CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

const LIMIT: Duration = Duration::from_secs(120);

fn fixture(text: &str) -> String {
    let guid = |parts: [&str; 5]| parts.join("-");
    text.replace("\r\n", "\n")
        .replace(
            "@@CLSID_SHELL_LINK@@",
            &guid(["00021401", "0000", "0000", "C000", "000000000046"]),
        )
        .replace(
            "@@IID_SHELL_LINK_W@@",
            &guid(["000214F9", "0000", "0000", "C000", "000000000046"]),
        )
        .replace(
            "@@IID_PROPERTY_STORE@@",
            &guid(["886D8EEB", "8CF2", "4446", "8D02", "CDBA1DBDCF99"]),
        )
        .replace(
            "@@IID_PERSIST_FILE@@",
            &guid(["0000010b", "0000", "0000", "C000", "000000000046"]),
        )
        .replace(
            "@@PKEY_APP_USER_MODEL_ID@@",
            &guid(["9F4C2855", "9F79", "4B39", "A8D0", "E1D42DE1D5F3"]),
        )
}

/// The reference's answer: its script in the in-box PowerShell, its values beside it.
fn old(ask: &Ask) -> i32 {
    let (script, values) = match ask {
        Ask::Make(it) => (
            fixture(include_str!("shortcut_scripts/shortcut_maker.ps1")),
            vec![
                ("LNK", it.link.as_str()),
                ("TARGET", it.target.as_str()),
                ("ARGS", it.arguments.as_str()),
                ("WORKDIR", it.working_folder.as_str()),
                ("ICON", it.icon.as_str()),
                ("AUMID", it.aumid.as_str()),
                ("DESC", it.description.as_str()),
            ],
        ),
        Ask::Read { link, root } => (
            fixture(include_str!("shortcut_scripts/shortcut_reader.ps1")),
            vec![("LNK", link.as_str()), ("ROOT", root.as_str())],
        ),
    };
    let values: Vec<(&str, Option<&str>)> = values
        .into_iter()
        .map(|(name, value)| (name, Some(value)))
        .collect();
    pwsh::run(&SystemStarter, &script, &values, LIMIT).expect("the reference's script ran")
}

fn new(ask: &Ask) -> i32 {
    SystemShell.ask(ask, LIMIT).expect("the shell answered")
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let folder =
            std::env::temp_dir().join(format!("car-shortcut-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        // The long spelling: a runner's own %TEMP% is an 8.3 name.
        Scratch(PathBuf::from(car_platform::cmdline::resolved(
            &folder.to_string_lossy(),
        )))
    }
    fn file(&self, relative: &str) -> PathBuf {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"MZ not a program").unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn read_text(read: impl FnOnce(&mut [u16]) -> windows::core::Result<()>) -> String {
    let mut buffer = vec![0u16; 40_000];
    match read(&mut buffer) {
        Ok(()) => {
            let end = buffer.iter().position(|&unit| unit == 0).unwrap();
            String::from_utf16_lossy(&buffer[..end])
        }
        Err(error) => format!("<{:#x}>", error.code().0),
    }
}

/// Everything a .lnk says, by name.
fn properties(link: &Path) -> Vec<(String, String)> {
    let path = wide(&text(link));
    std::thread::spawn(move || {
        let mut said = Vec::new();
        // SAFETY: this thread's own apartment, left up until the thread ends; every text is NUL-terminated and outlives
        // its call; every buffer is passed with its length.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
            let shell: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            let file: IPersistFile = shell.cast().unwrap();
            file.Load(PCWSTR(path.as_ptr()), STGM_READ).unwrap();
            let none = std::ptr::null_mut();
            for (name, flags) in [
                ("target", 0u32),
                ("target as stored", 4),
                ("target, 8.3", 1),
            ] {
                said.push((name, read_text(|b| shell.GetPath(b, none, flags))));
            }
            said.push(("arguments", read_text(|b| shell.GetArguments(b))));
            said.push((
                "working folder",
                read_text(|b| shell.GetWorkingDirectory(b)),
            ));
            said.push((
                "description",
                read_text(|b| shell.GetDescription(&mut b[..4096])),
            ));
            let mut index = -7;
            said.push(("icon", read_text(|b| shell.GetIconLocation(b, &mut index))));
            said.push(("icon index", index.to_string()));
            said.push(("show command", format!("{:?}", shell.GetShowCmd())));
            said.push(("hotkey", format!("{:?}", shell.GetHotkey())));
            let store: IPropertyStore = shell.cast().unwrap();
            let identity = store.GetValue(&PKEY_AppUserModel_ID).unwrap();
            said.push(("identity's kind", identity.vt().0.to_string()));
            // Windows itself drops the identity where the icon's path or the description is too long: no value then.
            let held = match identity.vt() {
                VT_LPWSTR => identity.Anonymous.Anonymous.Anonymous.pwszVal.to_string(),
                _ => Ok("<none>".to_owned()),
            };
            said.push(("identity", held.unwrap()));
            for index in 0..store.GetCount().unwrap() {
                let mut key = Default::default();
                store.GetAt(index, &mut key).unwrap();
                let value = store.GetValue(&key).unwrap();
                said.push(("property", format!("{:?} {} {value}", key.fmtid, key.pid)));
            }
        }
        said.into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect()
    })
    .join()
    .unwrap()
}

/// The inputs every maker is asked: plain, Unicode, spaced, quoted, past 260 characters, and the empty ones.
fn inputs(place: &Scratch) -> Vec<(&'static str, Contents)> {
    let plain = place.file("home\\app\\CodexAutoResumeSettings.exe");
    let icon = place.file("home\\codex-auto-resume.ico");
    let unicode = place.file("\u{c124}\u{ce58} \u{00e9}\u{1f600}\\\u{c571} \u{6f22}\u{5b57}.exe");
    let quoted = place.file("O'Brien\u{2019}s `$(x)` & {y}\\it's; a.exe");
    let percent = place.file("a %TEMP% b\\it.exe");
    let long = {
        let mut folder = place.0.join("long");
        while text(&folder).len() < 300 {
            folder = folder.join("a folder with a rather long name, forty");
        }
        folder.join("program.exe")
    };
    // Made through its extended form, so that it is there whatever this PC's long path setting.
    let verbatim = PathBuf::from(format!("\\\\?\\{}", text(&long)));
    std::fs::create_dir_all(verbatim.parent().unwrap()).unwrap();
    std::fs::write(&verbatim, b"MZ").unwrap();
    let windows = PathBuf::from(std::env::var("SystemRoot").unwrap()).join("notepad.exe");
    let link = place.0.join("made.lnk");
    let of = |target: &Path, arguments: &str, icon: Option<&Path>, aumid, description: &str| {
        Contents::of(
            &link,
            &Shortcut {
                target,
                arguments,
                icon,
                aumid,
                description,
            },
        )
    };
    let name = "Codex Auto Resume";
    let at = |link: PathBuf, mut contents: Contents| {
        contents.link = text(&link);
        contents
    };
    vec![
        (
            "plain",
            of(&plain, "--page settings", Some(&icon), None, name),
        ),
        (
            "no icon, no arguments",
            of(&plain, "", None, Some("Other.Aumid"), name),
        ),
        ("empty texts", of(&plain, "", None, Some(""), "")),
        (
            "unicode",
            of(
                &unicode,
                "\u{c778}\u{c790} \u{1f600}",
                Some(&unicode),
                None,
                "\u{ce5c}\u{ad6c} \u{0639}",
            ),
        ),
        (
            "quoted",
            of(
                &quoted,
                "-c \"a \\\"b\\\" 'c'\" %PATH% $env:X",
                Some(&quoted),
                None,
                "it\u{2019}s \"it\"",
            ),
        ),
        ("a variable's name", of(&percent, "", None, None, name)),
        (
            "not there",
            of(&place.0.join("gone\\x.exe"), "", None, None, name),
        ),
        ("Windows' own", of(&windows, "", Some(&windows), None, name)),
        ("long target", of(&long, "", None, None, name)),
        ("long icon", of(&plain, "", Some(&long), None, name)),
        (
            "long arguments",
            of(&plain, &"x ".repeat(3000), None, None, name),
        ),
        (
            "long description",
            of(&plain, "", None, None, &"d".repeat(1500)),
        ),
        (
            "a link in no folder",
            at(
                place.0.join("nowhere\\made.lnk"),
                of(&plain, "", None, None, name),
            ),
        ),
        (
            "a link past 260",
            at(
                long.with_file_name("made.lnk"),
                of(&plain, "", None, None, name),
            ),
        ),
    ]
}

/// The file with the times Windows copies into it from the target and its folders taken out: the header's three
/// FILETIMEs, and in each file or folder item of an ID list its modified time, and in its 0xBEEF0004 block the created
/// and accessed times and the number 38 bytes in, which Windows does not document. They move by themselves while a test runs
/// (a folder is read, a link is written beside the target): two runs of the reference's script differ in them too, as
/// they do in two numbers of Windows 11's own 58-byte root item.
fn without_times(mut bytes: Vec<u8>) -> Vec<u8> {
    if bytes.len() < 76 {
        return bytes;
    }
    bytes[28..52].fill(0);
    if bytes.len() > 136 && bytes[78..81] == [58, 0, 0x1F] {
        bytes[118..130].fill(0);
    }
    for at in 76..bytes.len().saturating_sub(42) {
        if bytes[at..at + 4] == [0x04, 0x00, 0xEF, 0xBE] {
            bytes[at + 4..at + 12].fill(0);
            bytes[at + 38..at + 42].fill(0);
            // The item this block closes: its size leads to the block's end, its modified time is 8 bytes in.
            let end = at - 4 + usize::from(u16::from_le_bytes([bytes[at - 4], bytes[at - 3]]));
            let item = (76..at - 12).rev().find(|&start| {
                let size = usize::from(u16::from_le_bytes([bytes[start], bytes[start + 1]]));
                start + size == end && matches!(bytes[start + 2], 0x30..=0x3F)
            });
            if let Some(item) = item {
                bytes[item + 8..item + 12].fill(0);
            }
        }
    }
    bytes
}

/// The offsets where two files differ, joined into runs.
fn runs(one: &[u8], other: &[u8]) -> Vec<(usize, usize)> {
    let mut found: Vec<(usize, usize)> = Vec::new();
    for at in 0..one.len().max(other.len()) {
        if one.get(at) != other.get(at) {
            match found.last_mut() {
                Some((_, end)) if *end == at => *end = at + 1,
                _ => found.push((at, at + 1)),
            }
        }
    }
    found
}

#[test]
fn every_property_is_the_one_the_reference_script_writes() {
    let place = Scratch::new("made");
    for (name, contents) in inputs(&place) {
        let link = PathBuf::from(&contents.link);
        let ask = Ask::Make(contents);
        let mut made = Vec::new();
        for maker in [old as fn(&Ask) -> i32, new] {
            let code = maker(&ask);
            let bytes = std::fs::read(&link).ok();
            let said = bytes.as_ref().map(|_| properties(&link));
            made.push((code, said, bytes));
            let _ = std::fs::remove_file(&link);
        }
        let (new, old) = (made.pop().unwrap(), made.pop().unwrap());
        assert_eq!(new.0, old.0, "{name}: the answer");
        assert_eq!(new.1, old.1, "{name}: the properties");
        let (one, other) = (old.2.unwrap_or_default(), new.2.unwrap_or_default());
        println!(
            "{name}: code {}, {} bytes, differing at {:?}",
            old.0,
            one.len(),
            runs(&one, &other)
        );
        let left = runs(&without_times(one), &without_times(other));
        assert!(left.is_empty(), "{name}: the bytes differ at {left:?}");
    }
}

#[test]
fn what_is_written_is_what_was_asked() {
    let place = Scratch::new("asked");
    let (_, contents) = inputs(&place).swap_remove(0);
    let link = PathBuf::from(&contents.link);
    assert_eq!(new(&Ask::Make(contents.clone())), 0);
    let said = properties(&link);
    let value = |name: &str| {
        let (_, value) = said.iter().find(|(each, _)| each == name).unwrap();
        value.as_str()
    };
    assert_eq!(value("target"), contents.target);
    assert_eq!(value("arguments"), "--page settings");
    assert_eq!(
        value("working folder"),
        text(Path::new(&contents.target).parent().unwrap())
    );
    assert_eq!(value("icon"), contents.icon);
    assert_eq!(value("icon index"), "0");
    assert_eq!(value("description"), "Codex Auto Resume");
    assert_eq!(value("identity"), car_platform::startup::AUMID);
    assert_eq!(value("identity's kind"), "31", "VT_LPWSTR");
}

#[test]
fn the_reader_answers_the_reference_scripts_code() {
    let place = Scratch::new("read");
    let home = place.0.join("home");
    let inside = place.file("home\\app\\x.exe");
    let outside = place.file("home-other\\x.exe");
    let mut links = Vec::new();
    let mut link = |name: &str, target: &Path| {
        let at = place.0.join(name);
        let contents = Contents::of(
            &at,
            &Shortcut {
                target,
                arguments: "",
                icon: None,
                aumid: None,
                description: "d",
            },
        );
        assert_eq!(new(&Ask::Make(contents)), 0, "{name}");
        links.push(at.clone());
        at
    };
    let good = link("inside.lnk", &inside);
    link("outside.lnk", &outside);
    link("the folder itself.lnk", &home);
    link("a drive.lnk", Path::new("C:\\"));
    link("no such drive.lnk", Path::new("Q:\\x\\y.exe"));
    link("not there.lnk", &home.join("gone.exe"));
    let bytes = std::fs::read(&good).unwrap();
    let mut raw = |name: &str, bytes: &[u8]| {
        let at = place.0.join(name);
        std::fs::write(&at, bytes).unwrap();
        links.push(at);
    };
    raw("empty.lnk", b"");
    raw("text.lnk", b"not a shortcut");
    raw("garbage.lnk", &[0x4c; 400]);
    raw("UPPER.LNK", &bytes);
    raw("another kind.txt", &bytes);
    for cut in [10, 76, 100, 200, bytes.len() - 20] {
        raw(&format!("cut at {cut}.lnk"), &bytes[..cut]);
    }
    links.push(place.0.join("no such file.lnk"));
    let mut asks: Vec<(String, String)> =
        links.iter().map(|each| (text(each), text(&home))).collect();
    let roots = [
        format!("{}\\", text(&home)),
        text(&home).to_uppercase(),
        text(&home).replace('\\', "/"),
        format!("{}\\app\\..", text(&home)),
        "C:\\".to_owned(),
        text(&home)[..text(&home).len() - 1].to_owned(),
        format!("\\\\?\\{}", text(&home)),
        format!("{}\\{}", text(&home), "long\\".repeat(60)),
        "C:\\a|b".to_owned(),
        "C:\\a*b".to_owned(),
        "C:\\a?b".to_owned(),
        "C:\\a:b".to_owned(),
        "C:\\a\tb".to_owned(),
        "".to_owned(),
        " ".to_owned(),
    ];
    asks.extend(roots.into_iter().map(|root| (text(&good), root)));
    let mut seen = std::collections::BTreeSet::new();
    let mut wrong = Vec::new();
    let asks: Vec<Ask> = asks
        .into_iter()
        .map(|(link, root)| Ask::Read { link, root })
        .collect();
    let want: Vec<i32> = std::thread::scope(|scope| {
        let running: Vec<_> = asks
            .chunks(asks.len().div_ceil(4))
            .map(|part| scope.spawn(move || part.iter().map(old).collect::<Vec<i32>>()))
            .collect();
        running
            .into_iter()
            .flat_map(|each| each.join().unwrap())
            .collect()
    });
    for (ask, want) in asks.into_iter().zip(want) {
        let got = new(&ask);
        seen.insert(want);
        if want != got {
            wrong.push((ask, want, got));
        }
    }
    assert!(wrong.is_empty(), "(asked, the script's, ours): {wrong:#?}");
    assert_eq!(Vec::from_iter(seen), [0, 1, 3, 4], "every code was met");
    assert_eq!(
        std::fs::read(&good).unwrap(),
        bytes,
        "reading saves nothing"
    );
}

#[test]
fn a_file_that_is_held_or_read_only_is_answered_as_the_script_answers() {
    use std::os::windows::fs::OpenOptionsExt;
    let place = Scratch::new("held");
    let (_, contents) = inputs(&place).swap_remove(0);
    let link = PathBuf::from(&contents.link);
    let make = Ask::Make(contents.clone());
    let read = Ask::Read {
        link: contents.link.clone(),
        root: text(&place.0),
    };
    assert_eq!(new(&make), 0);
    let before = std::fs::read(&link).unwrap();
    // Over a shortcut that is there.
    assert_eq!((old(&make), new(&make)), (0, 0), "there already");
    {
        let _held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&link)
            .unwrap();
        assert_eq!((old(&make), new(&make)), (1, 1), "held: make");
        assert_eq!(old(&read), new(&read), "held: read");
    }
    let mut permissions = std::fs::metadata(&link).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&link, permissions.clone()).unwrap();
    assert_eq!((old(&make), new(&make)), (1, 1), "read-only: make");
    assert_eq!((old(&read), new(&read)), (0, 0), "read-only: read");
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(&link, permissions).unwrap();
    assert_eq!(std::fs::read(&link).unwrap().len(), before.len());
    // A folder at the name.
    std::fs::remove_file(&link).unwrap();
    std::fs::create_dir(&link).unwrap();
    assert_eq!((old(&make), new(&make)), (1, 1), "a folder: make");
    assert_eq!(old(&read), new(&read), "a folder: read");
}

#[test]
fn a_value_the_reference_never_passed_on_is_never_handed_to_the_shell() {
    let place = Scratch::new("bounds");
    let (_, good) = inputs(&place).swap_remove(0);
    for value in ["a\0b".to_owned(), "x".repeat(pwsh::MAX_VALUE + 1)] {
        let mut contents = good.clone();
        contents.description = value;
        let ask = Ask::Make(contents);
        assert_eq!(SystemShell.ask(&ask, LIMIT), Err(NoAnswer));
        assert!(!Path::new(&good.link).exists());
    }
}

#[test]
fn a_shell_that_does_not_answer_is_left_behind_at_the_limit() {
    let late = Arc::new(Mutex::new(None));
    let (seen, (release, hold)) = (late.clone(), std::sync::mpsc::channel::<()>());
    let started = Instant::now();
    let answer = within(Duration::from_millis(200), move |abandoned| {
        let _ = hold.recv();
        *seen.lock().unwrap() = Some(abandoned.load(Ordering::SeqCst));
        0
    });
    assert_eq!(answer, Err(NoAnswer));
    assert!(started.elapsed() >= Duration::from_millis(200));
    assert!(started.elapsed() < Duration::from_secs(20), "it waited on");
    release.send(()).unwrap();
    while late.lock().unwrap().is_none() {
        assert!(started.elapsed() < Duration::from_secs(30));
        std::thread::yield_now();
    }
    assert_eq!(*late.lock().unwrap(), Some(true), "the late one is told");
    assert_eq!(within(LIMIT, |_: &AtomicBool| 3), Ok(3));
    let panicked = within(LIMIT, |_: &AtomicBool| {
        std::panic::resume_unwind(Box::new("a bug"))
    });
    assert_eq!(panicked, Err(NoAnswer), "a panic stays inside");
}

#[test]
fn the_callers_apartment_is_untouched() {
    let place = Scratch::new("apartment");
    let (_, contents) = inputs(&place).swap_remove(0);
    std::thread::spawn(move || {
        assert_eq!(new(&Ask::Make(contents.clone())), 0);
        // SAFETY: this thread's own apartment, opened and closed here.
        unsafe {
            // S_OK, not S_FALSE (already up) nor RPC_E_CHANGED_MODE (up as another kind).
            assert_eq!(CoInitializeEx(None, COINIT_MULTITHREADED).0, 0);
            assert_eq!(new(&Ask::Make(contents)), 0, "from a multithreaded caller");
            CoUninitialize();
        }
    })
    .join()
    .unwrap();
}

/// A shell that answers what it is told to and writes down what it was asked.
struct Says {
    answer: Result<i32, NoAnswer>,
    asked: Mutex<Vec<(Ask, Duration)>>,
}

impl Shell for Says {
    fn ask(&self, ask: &Ask, limit: Duration) -> Result<i32, NoAnswer> {
        self.asked.lock().unwrap().push((ask.clone(), limit));
        self.answer
    }
}

#[test]
fn what_a_person_reads_is_what_it_was_and_the_limit_is_sixty_seconds() {
    let place = Scratch::new("words");
    let home = place.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let link = place.0.join(shortcut::SHORTCUT_NAME);
    std::fs::write(&link, b"theirs").unwrap();
    let cases = [
        (Ok(0), Ok(true)),
        (Ok(3), Ok(false)),
        (Ok(4), Ok(false)),
        (Ok(1), Err("The shortcut on the Desktop could not be read")),
        (
            Err(NoAnswer),
            Err("The shortcut on the Desktop could not be read"),
        ),
    ];
    for (answer, want) in cases {
        let shell = Says {
            answer,
            asked: Mutex::new(Vec::new()),
        };
        let got = shortcut::inside(&shell, &link, &home);
        assert_eq!(got, want.map_err(ShortcutError::Failed), "{answer:?}");
        let asked = shell.asked.into_inner().unwrap();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].1, Duration::from_secs(60));
    }
}
