//! This PC's own report and *Worked here* read the published product's log lines and records as 0.1.4 does.
use crate::control::{control_at, field};
use crate::world::Scene;
use car_machine::{
    json::{self, Value},
    pyval,
};
use std::{fs, os::windows::process::CommandExt, path::Path, process::Command};

fn answers(root: &Path) -> Vec<Value> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = here.ancestors().nth(3).unwrap().join("src");
    let mut cmd = Command::new(include!("../../../python.in"));
    for name in [
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "TMP",
        "TEMP",
    ] {
        cmd.env(name, root);
    }
    let done = cmd
        .arg("-B")
        .arg(here.join("golden/export_report.py"))
        .arg(root)
        .env("PYTHONUTF8", "1")
        .env_remove("PYTHONOPTIMIZE")
        .env("PYTHONPATH", source)
        .creation_flags(0x0800_0000)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&done.stderr);
    assert!(done.status.success(), "{said}");
    json::from_slice(&fs::read(root.join("answers.json")).unwrap())
        .unwrap()
        .into_array()
        .unwrap()
}

/// What the shared core says for every product. Asked for by itself in the last test.
const FIXED: [&str; 3] = ["windows", "rule", "note"];

#[test]
fn the_own_report_is_the_published_one() {
    compared("report", false);
}

#[test]
#[ignore = "the shared core writes Codex's two sentences and no Windows version"]
fn the_own_report_says_it_in_this_products_words() {
    compared("report-words", true);
}

fn compared(name: &str, whole: bool) {
    let scene = Scene::new(name);
    for answer in answers(&scene.root) {
        let folder = pyval::text(field(&answer, "home")).unwrap();
        let home = scene.root.join(folder);
        let manifest = home.join(product_names::MANIFEST_PATH);
        fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        fs::write(manifest, r#"{"name":"example","version":"0.1.5"}"#).unwrap();
        let control = control_at(&home, &scene.root.join("nobody"));
        let view = field(&answer, "view");
        let made = control.own_report_with(Some(Some(view.clone()))).unwrap();
        let mut report = made.into_object().unwrap();
        if let Some(text) = report.get("text") {
            report = json::from_str(pyval::text(text).unwrap())
                .unwrap()
                .into_object()
                .unwrap();
            assert_eq!(report.shift_remove("product_version"), Some("0.1.5".into()));
            assert!(report.shift_remove("recorded_at").is_some());
        }
        let mut wanted = field(&answer, "report").clone().into_object().unwrap();
        if !whole {
            for name in FIXED {
                assert_eq!(
                    report.shift_remove(name).is_some(),
                    wanted.shift_remove(name).is_some()
                );
            }
        }
        let at = format!("{folder} {view:?}");
        assert_eq!(report, wanted, "{at}");
        let worked = control.worked_here(view).to_value();
        assert_eq!(&worked, field(&answer, "worked"), "{at}");
    }
}
