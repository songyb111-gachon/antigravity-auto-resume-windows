//! #75 (seat movedapp): the Codex app moved to another drive is recognized, through the WindowsApps folder Windows
//! itself reports - tests/test_moved_app_drive.py's cases, on car-codex's pairing.
//!
//! Windows moves a Store app to another drive (Settings > Apps > Move) as `D:\WindowsApps\<package>`, keeps a junction
//! at `%ProgramW6432%\WindowsApps\<package>` and names the moved app's processes by their D: path. The matchers accept,
//! besides that folder, the WindowsApps folder(s) the package manager reports for the Codex app's package
//! (`System::package_roots`), each folder as written and as resolved - and no WindowsApps folder Windows did not name.
//! Every process list, package folder and junction is a stand-in's; the package engine on disk is a scratch file.
//! One test, its cases in turn: the pairing's module state is one per process.

use std::path::PathBuf;
use std::sync::Mutex;

use car_codex::errors::{Error, Result};
use car_codex::pairing;
use car_codex::system::{System, object};
use car_machine::domain::ids::codex_app_family;
use car_machine::json::Value;

const NATIVE: &str = "C:\\Program Files";
const PUBLISHER: &str = "2p2nqsd0c76g0";

fn package() -> String {
    format!("OpenAI.Codex_26.1201.5006.0_x64__{PUBLISHER}")
}

fn moved() -> String {
    format!("D:\\WindowsApps\\{}", package())
}

fn registered() -> String {
    format!("{NATIVE}\\WindowsApps\\{}", package())
}

/// What the stand-in's package manager answers: folders, or a refusal.
#[derive(Clone)]
enum Roots {
    Folders(Vec<String>),
    Refused(fn() -> Error),
}

struct Stand {
    native: String,
    roots: Mutex<Roots>,
    /// A junction: a folder as written, and where it resolves to.
    junction: Option<(String, String)>,
    asked: Mutex<usize>,
}

impl Stand {
    fn new(native: &str, roots: Roots) -> Stand {
        pairing::reset();
        Stand {
            native: native.to_owned(),
            roots: Mutex::new(roots),
            junction: None,
            asked: Mutex::new(0),
        }
    }

    fn report(&self, roots: Roots) {
        pairing::forget_inventory();
        *self.roots.lock().unwrap() = roots;
    }

    fn asked(&self) -> usize {
        *self.asked.lock().unwrap()
    }
}

impl System for Stand {
    fn env(&self, name: &str) -> Option<String> {
        name.eq_ignore_ascii_case("ProgramW6432")
            .then(|| self.native.clone())
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> Result<Value> {
        Err(Error::Os)
    }
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        Err(None)
    }
    fn own_pid(&self) -> i64 {
        4242
    }
    fn monotonic(&self) -> f64 {
        1000.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        if let Some((from, to)) = &self.junction
            && let Some(rest) = text.strip_prefix(from.as_str())
        {
            return Some(format!("{to}{rest}"));
        }
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, family: &str) -> Result<Vec<String>> {
        assert_eq!(family, codex_app_family());
        *self.asked.lock().unwrap() += 1;
        match self.roots.lock().unwrap().clone() {
            Roots::Folders(folders) => Ok(folders),
            Roots::Refused(error) => Err(error()),
        }
    }
}

fn row(pid: i64, parent: i64, path: &str, created: i64) -> Value {
    object(vec![
        ("pid", Value::from(pid)),
        ("parent", Value::from(parent)),
        ("path", Value::from(path)),
        ("created", Value::from(created)),
        ("family", Value::from(codex_app_family().as_str())),
    ])
}

/// The app's main, a helper and its server, all of the package in `folder`.
fn rows_in(folder: &str) -> Vec<Value> {
    vec![
        row(10, 1, &format!("{folder}\\app\\ChatGPT.exe"), 100),
        row(11, 10, &format!("{folder}\\app\\ChatGPT.exe"), 110),
        row(20, 11, &format!("{folder}\\app\\resources\\codex.exe"), 200),
    ]
}

fn mains(system: &dyn System, rows: &[Value]) -> Vec<String> {
    pairing::app_mains(system, rows)
        .unwrap()
        .iter()
        .map(|each| match each {
            Value::Object(map) => format!("{:?}", map.get("pid")),
            _ => String::new(),
        })
        .collect()
}

fn refused(system: &dyn System, rows: &[Value], label: &str) {
    assert!(mains(system, rows).is_empty(), "{label}: a main");
    assert!(
        !pairing::app_running(system, rows).unwrap(),
        "{label}: running"
    );
    assert!(
        pairing::server_engines(system, rows).is_err(),
        "{label}: served engines"
    );
}

fn scratch() -> PathBuf {
    let root = std::env::temp_dir().join(format!("car-v0627-movedapp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    root
}

#[test]
fn a_moved_app_is_recognized_through_the_folder_windows_reports() {
    let one = 1;
    // The moved app: its main, its server, the package's other places; one package manager question for the pass.
    let stand = Stand::new(NATIVE, Roots::Folders(vec![moved()]));
    let rows = rows_in(&moved());
    assert_eq!(mains(&stand, &rows).len(), one, "the moved app's main");
    assert!(pairing::app_running(&stand, &rows).unwrap());
    assert!(
        pairing::app_running(&stand, &rows[2..]).unwrap(),
        "the package's engine alone says the app runs"
    );
    assert_eq!(
        pairing::server_engines(&stand, &rows).unwrap(),
        vec![format!("{}\\app\\resources\\codex.exe", moved())]
    );
    assert!(pairing::package_app(
        &stand,
        &format!("{}\\app\\ChatGPT.exe", moved())
    ));
    assert!(pairing::main_slot(
        &stand,
        &format!("{}\\app\\ChatGPT.exe", moved())
    ));
    assert!(pairing::main_place(
        &stand,
        &format!("{}\\OpenAI Codex.exe", moved())
    ));
    assert!(!pairing::engine_row(
        &stand,
        &object(vec![(
            "path",
            Value::from(format!("{}\\app\\Codex.exe", moved()).as_str())
        )])
    ));
    assert_eq!(
        stand.asked(),
        1,
        "one package manager question for the whole pass"
    );

    // Another case, a trailing separator.
    let stand = Stand::new(
        NATIVE,
        Roots::Folders(vec![format!("{}\\", moved().to_lowercase())]),
    );
    assert_eq!(
        mains(&stand, &rows_in(&moved())).len(),
        one,
        "case and separator"
    );

    // The default folder asks nothing of the package manager.
    let stand = Stand::new(NATIVE, Roots::Folders(vec![moved()]));
    let rows = rows_in(&registered());
    assert_eq!(mains(&stand, &rows).len(), one);
    assert!(pairing::app_running(&stand, &rows).unwrap());
    assert!(pairing::server_engines(&stand, &rows).is_ok());
    assert_eq!(
        stand.asked(),
        0,
        "an app where Store apps are installed is matched as v0.6.26 matched it"
    );

    // Followed without a restart.
    let stand = Stand::new(NATIVE, Roots::Folders(Vec::new()));
    let rows = rows_in(&moved());
    assert!(mains(&stand, &rows).is_empty());
    stand.report(Roots::Folders(vec![moved()]));
    assert_eq!(mains(&stand, &rows).len(), one, "a moved app is followed");

    // The registered folder, a junction: resolved, it names the moved one.
    let mut stand = Stand::new(NATIVE, Roots::Folders(vec![registered()]));
    stand.junction = Some((registered(), moved()));
    let rows = rows_in(&moved());
    assert_eq!(mains(&stand, &rows).len(), one, "the junction resolved");
    assert!(pairing::app_running(&stand, &rows).unwrap());

    // Still refused: a WindowsApps folder Windows did not report.
    let stand = Stand::new(NATIVE, Roots::Folders(vec![moved()]));
    refused(
        &stand,
        &rows_in(&format!("E:\\WindowsApps\\{}", package())),
        "E:",
    );
    refused(
        &stand,
        &rows_in(&format!("D:\\Other\\WindowsApps\\{}", package())),
        "D:\\Other",
    );

    // A reported folder whose parent is not WindowsApps adds nothing.
    let apps = format!("D:\\Apps\\{}", package());
    let stand = Stand::new(NATIVE, Roots::Folders(vec![apps.clone()]));
    refused(&stand, &rows_in(&apps), "D:\\Apps");
    refused(&stand, &rows_in(&moved()), "D:\\WindowsApps unreported");

    // A reported folder that is no Codex package adds nothing.
    for root in [
        "D:\\WindowsApps\\Other.App_1.0.0.0_x64__abcdefghijklm".to_owned(),
        "D:\\WindowsApps\\OpenAI.Codex_26.1.0.0_x64__0000000000000".to_owned(),
        "D:\\WindowsApps".to_owned(),
        "D:\\".to_owned(),
        String::new(),
    ] {
        let stand = Stand::new(NATIVE, Roots::Folders(vec![root.clone()]));
        refused(&stand, &rows_in(&moved()), &root);
    }

    // The package manager failing is v0.6.26.
    for error in [
        (|| Error::Adapter("windows_required")) as fn() -> Error,
        || Error::Os,
        || Error::Python("ValueError"),
    ] {
        let stand = Stand::new(NATIVE, Roots::Refused(error));
        refused(&stand, &rows_in(&moved()), "refused");
        assert_eq!(mains(&stand, &rows_in(&registered())).len(), one);
    }

    // Another publisher and `..` stay refused in a reported folder.
    let stand = Stand::new(NATIVE, Roots::Folders(vec![moved()]));
    let other = rows_in("D:\\WindowsApps\\OpenAI.Codex_26.1201.5006.0_x64__0000000000000");
    assert!(mains(&stand, &other).is_empty());
    assert!(pairing::server_engines(&stand, &other).is_err());
    let same = rows_in(&format!(
        "{NATIVE}\\WindowsApps\\OpenAI.Codex_26.1201.5006.0_x64__0000000000000"
    ));
    assert_eq!(
        pairing::app_running(&stand, &other).unwrap(),
        pairing::app_running(&stand, &same).unwrap(),
        "any publisher's ChatGPT.exe there reads as v0.6.26 reads one in %ProgramW6432%"
    );
    let dots = format!("{}\\app\\..\\app\\ChatGPT.exe", moved());
    assert!(!pairing::package_file(&stand, &dots));
    assert!(!pairing::package_app(&stand, &dots));
    assert!(!pairing::package_file(&stand, &moved()));

    // The package's engine on disk, with the app closed: the folder as the package manager names it (a junction at
    // the registered place) and its resolved place in the moved WindowsApps.
    let root = scratch();
    let native = root.join("C");
    let written = native.join("WindowsApps").join(package());
    let engine = written.join("app").join("resources").join("codex.exe");
    std::fs::create_dir_all(engine.parent().unwrap()).unwrap();
    std::fs::write(&engine, b"MZ-package").unwrap();
    let elsewhere = root.join("D").join("WindowsApps").join(package());
    let mut stand = Stand::new(
        native.to_str().unwrap(),
        Roots::Folders(vec![written.to_str().unwrap().to_owned()]),
    );
    stand.junction = Some((
        written.to_str().unwrap().to_owned(),
        elsewhere.to_str().unwrap().to_owned(),
    ));
    let found = pairing::package_engines(&stand).unwrap();
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        found,
        vec![format!(
            "{}\\app\\resources\\codex.exe",
            elsewhere.to_str().unwrap()
        )],
        "the package engine at its resolved place"
    );
}

/// Beside #75: the VS Code extension's engine whose extensions folder is a junction to another drive. Windows names
/// the process by the junction's target, so the folder is taken as written and as resolved - nothing wider.
struct Extension {
    junction: Option<(String, String)>,
}

impl System for Extension {
    fn env(&self, name: &str) -> Option<String> {
        name.eq_ignore_ascii_case("USERPROFILE")
            .then(|| r"C:\Users\ExampleUser".to_owned())
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> Result<Value> {
        Err(Error::Os)
    }
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        Err(None)
    }
    fn own_pid(&self) -> i64 {
        4242
    }
    fn monotonic(&self) -> f64 {
        1000.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        self.junction
            .as_ref()
            .map(|(from, to)| match text.strip_prefix(from.as_str()) {
                Some(rest) => format!("{to}{rest}"),
                None => text.to_owned(),
            })
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

#[test]
fn the_extension_engine_through_a_junction_is_the_extension_s() {
    let written = r"C:\Users\ExampleUser\.vscode\extensions";
    let target = r"E:\vscode\extensions";
    let engine = r"\openai.chatgpt-26.1.0-win32-x64\bin\windows-x86_64\codex.exe";
    let linked = Extension {
        junction: Some((
            r"C:\Users\ExampleUser\.vscode".to_owned(),
            r"E:\vscode".to_owned(),
        )),
    };
    assert!(pairing::extension_engine(
        &linked,
        &format!("{written}{engine}")
    ));
    assert!(
        pairing::extension_engine(&linked, &format!("{target}{engine}")),
        "the extension's engine as Windows names it, the junction followed"
    );
    assert!(pairing::extension_engine(
        &linked,
        &format!("{}{}", target.to_uppercase(), engine)
    ));
    // Nothing wider: another folder, another drive's extensions Windows did not resolve to, the shape as before.
    for path in [
        format!(r"D:\vscode\extensions{engine}"),
        format!(r"E:\other\extensions{engine}"),
        format!(r"{target}\other.extension-1\codex.exe"),
        format!(r"{target}\openai.chatgpt-\codex.exe"),
        format!(r"{target}\openai.chatgpt-1\node.exe"),
        format!(r"{target}\openai.chatgpt-1\a\\codex.exe"),
    ] {
        assert!(!pairing::extension_engine(&linked, &path), "{path}");
    }
    // No junction (resolved as written), or a folder that cannot be resolved: as v0.6.26.
    for system in [
        Extension {
            junction: Some((String::new(), String::new())),
        },
        Extension { junction: None },
    ] {
        assert!(pairing::extension_engine(
            &system,
            &format!("{written}{engine}")
        ));
        assert!(!pairing::extension_engine(
            &system,
            &format!("{target}{engine}")
        ));
    }
}
