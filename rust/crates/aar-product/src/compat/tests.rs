use super::*;
use crate::fixture::{Scratch, facts};
use app_antigravity::relay::document::{Beat, Identity};

fn setup(tag: &str) -> Scratch {
    let folder = Scratch::new(tag);
    let files = data(folder.0.to_str().unwrap());
    std::fs::create_dir_all(&files).unwrap();
    for (key, file) in [
        ("data", product_names::COMPAT_DATA),
        ("table", product_names::REPORTED),
    ] {
        std::fs::write(files.join(file), facts()[key].to_string()).unwrap();
    }
    folder
}

fn expected(key: &str) -> Value {
    car_machine::json::from_str(&facts()[key].to_string()).unwrap()
}

fn running(home: &Path) -> Desktop {
    Desktop {
        home: Some(home.to_owned()),
        relay: Some(RelayStatus::On(Beat {
            identity: Identity {
                pid: 42,
                started_at: 1760000000.0,
            },
            version: None,
            takes_model: false,
            takes_records: false,
            drop_folder: "requests",
        })),
        version: Some("2.3.4".into()),
        source: Executable::Running,
        unsure: false,
        agy: true,
    }
}

#[test]
fn setup_needs_one_trusted_location() {
    let path = Path::new(r"D:\invented\Antigravity.exe");
    assert_eq!(
        location(&Installation::Running(path.into())),
        Some((path, Executable::Running))
    );
    assert_eq!(
        location(&Installation::Default(path.into())),
        Some((path, Executable::DefaultFolder))
    );
    assert_eq!(location(&Installation::Ambiguous), None);
    assert_eq!(location(&Installation::Unknown), None);
}

#[test]
fn public_view() {
    let scratch = setup("view");
    let view = running(&scratch.0).view(scratch.0.to_str().unwrap(), &scratch.0, false);
    assert_eq!(view, expected("view"));
}

#[test]
fn shown_in_the_status() {
    let scratch = setup("shown");
    let root = scratch.0.to_str().unwrap();
    let mut desktop = running(&scratch.0);
    desktop.agy = false;
    let mut shown = desktop.shown(root, &scratch.0).unwrap();
    assert_eq!(shown.shift_remove("relay_word"), Some("on".into()));
    assert_eq!(shown.shift_remove("quota_found"), Some(false.into()));
    // The published nine fields: no folder, no process, no counts of other people's reports.
    desktop.agy = true;
    let mut wanted = expected("summary").into_object().unwrap();
    assert_eq!(
        wanted.insert("agy_found".into(), false.into()),
        Some(true.into())
    );
    assert_eq!(shown, wanted);
    desktop.relay = Some(RelayStatus::Off);
    let shown = desktop.shown(root, &scratch.0).unwrap();
    assert_eq!(shown["relay"], "off".into());
    assert_eq!(shown["relay_word"], "no_answer".into());
}

#[test]
fn a_report_names_the_version_and_what_was_checked() {
    let said = |version: Value, word: &str| {
        let view = object([("version", version), ("compatibility", word.into())]);
        let said = Antigravity::default().reported(&view)?;
        Some((said.version, said.checked))
    };
    for word in ["VERIFIED", "CHECKED", "COMPATIBLE"] {
        let wanted = Some(("2.3.4".to_owned(), vec!["engine_present"]));
        assert_eq!(said("2.3.4".into(), word), wanted);
    }
    for word in ["FAILED_HERE", "INCOMPATIBLE", "UNKNOWN", "verified", ""] {
        assert_eq!(
            said("2.3.4".into(), word),
            Some(("2.3.4".to_owned(), vec![]))
        );
    }
    assert_eq!(said(Value::Null, "VERIFIED"), None);
}

#[test]
fn private_to_public() {
    let scratch = setup("private");
    let view = running(&scratch.0).view(scratch.0.to_str().unwrap(), &scratch.0, true);
    let Value::Object(fields) = &view else {
        panic!()
    };
    assert!(matches!(fields.get("identity"), Some(Value::Array(_))));
    assert!(matches!(fields.get("home"), Some(Value::Str(_))));
    let public = Antigravity::default()
        .compatibility()
        .unwrap()
        .summary(&view);
    assert_eq!(public, Some(expected("summary")));
}

#[test]
fn import_and_refusal() {
    let scratch = setup("import");
    let at = Installed {
        project_root: scratch.0.to_str().unwrap(),
        version: "0".into(),
        now: 0.0,
    };
    let import = |file| {
        let path = data(at.project_root).join(file);
        Antigravity::default()
            .import(
                &at,
                &scratch.0,
                &path.to_str().unwrap().into(),
                &Value::Null,
            )
            .ok()
    };
    assert_eq!(
        import(product_names::COMPAT_DATA),
        Some(expected("imported"))
    );
    let old = std::fs::read(cache(&scratch.0)).unwrap();
    assert_eq!(import(product_names::REPORTED), Some(expected("refused")));
    assert_eq!(std::fs::read(cache(&scratch.0)).unwrap(), old);
}

#[test]
fn named_cli_alone() {
    let scratch = Scratch::new("agy");
    let root = &scratch.0;
    let bin = root.join("agy/bin");
    std::fs::create_dir_all(&bin).unwrap();
    let file = bin.join("agy.exe");
    std::fs::write(&file, b"fixture only").unwrap();
    assert!(found_cli(root, root, None, root, ""));
    assert!(found_cli(root, root, Some(&file), root, ""));
    assert!(!found_cli(
        root,
        root,
        Some(&root.join("absent.exe")),
        root,
        ""
    ));
}

/// `tests/test_desktop_compat.py`'s refresh: the one line and the exit code have to agree.
#[test]
fn the_refresh_runs_the_installations_own_bootstrap() {
    let scratch = Scratch::new("refresh");
    let root = scratch.0.to_str().unwrap();
    let said = |script: Option<&str>| {
        let file = scratch.0.join("scripts/bootstrap.ps1");
        if let Some(text) = script {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let home = "if ($env:ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME -cne (Split-Path $PSScriptRoot)) { exit 9 }";
            std::fs::write(
                file,
                format!("param([switch]$Compatibility)\n{home}\n{text}"),
            )
            .unwrap();
        }
        let answer = refreshed(root, &scratch.0).unwrap().into_object().unwrap();
        ["answer", "sequence", "reason"].map(|key| answer[key].clone())
    };
    let none = Value::Null;
    assert_eq!(
        said(None),
        ["incomplete".into(), none.clone(), none.clone()]
    );
    for (line, code, wanted) in [
        (
            "refreshed 12",
            0,
            ["refreshed".into(), 12.into(), none.clone()],
        ),
        (
            "refused rollback",
            13,
            ["refused".into(), none.clone(), "rollback".into()],
        ),
        (
            "unavailable",
            12,
            ["unavailable".into(), none.clone(), none.clone()],
        ),
        (
            "refreshed 12",
            13,
            ["failed".into(), none.clone(), none.clone()],
        ),
    ] {
        let script = format!(
            "if (-not $Compatibility) {{ exit 8 }}\nWrite-Host 'compatibility: {line}'\nexit {code}"
        );
        assert_eq!(said(Some(&script)), wanted, "{line} {code}");
    }
}

#[test]
fn only_the_window_is_given_rows() {
    let scratch = setup("rows");
    let desktop = running(&scratch.0);
    let plain = desktop.view(scratch.0.to_str().unwrap(), &scratch.0, false);
    let product = Antigravity::keeping_data_in(&scratch.0);
    assert_eq!(product.carded(plain.clone(), &desktop, Some("en")), plain);
    let label = |chosen| {
        let window = Antigravity::keeping_data_in(&scratch.0).with_rows();
        let card = window.carded(plain.clone(), &desktop, Some(chosen));
        let Ok(Value::Array(rows)) = pyval::get(&card, "rows") else {
            panic!("no rows")
        };
        assert_eq!(rows.len(), 9);
        pyval::get(&rows[1], "value").unwrap().clone()
    };
    assert!(pyval::text(&label("en")).unwrap().contains("2.3.4"));
    assert_ne!(label("en"), label("ko"));
}
