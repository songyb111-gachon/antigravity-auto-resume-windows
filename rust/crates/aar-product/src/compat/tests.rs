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
    assert_eq!(
        product.for_display(plain.clone(), &desktop, Some("en")),
        plain
    );
    let label = |chosen| {
        let window = Antigravity::keeping_data_in(&scratch.0).with_rows();
        let card = window.with_counts(window.for_display(plain.clone(), &desktop, Some(chosen)));
        let Ok(Value::Array(rows)) = pyval::get(&card, "rows") else {
            panic!("no rows")
        };
        assert_eq!(rows.len(), 9);
        pyval::get(&rows[1], "value").unwrap().clone()
    };
    assert!(pyval::text(&label("en")).unwrap().contains("2.3.4"));
    assert_ne!(label("en"), label("ko"));
}

#[test]
fn desktop_rows_follow_the_local_counts() {
    let scratch = setup("counts");
    let product = Antigravity::keeping_data_in(&scratch.0).with_rows();
    let mut desktop = running(&scratch.0);
    desktop.agy = false;
    desktop.relay = Some(RelayStatus::Off);
    let mut view = desktop
        .view(scratch.0.to_str().unwrap(), &scratch.0, false)
        .into_object()
        .unwrap();
    let counts = |state: &str| {
        object([
            ("state", state.into()),
            ("recovered", 3.into()),
            ("worked", 3.into()),
            ("failed", 2.into()),
            ("neither", 1.into()),
            ("both", 1.into()),
        ])
    };
    for (other, here, expected, local, legends) in [
        (
            "reported",
            "counted",
            "worked 3 · failed 2 · neither 1 · counted in both: 1",
            "recovered 3 · failed 2 · neither 1",
            vec!["compat.reported.meaning", "compat.local.meaning"],
        ),
        (
            "none_yet",
            "none_yet",
            "compat.reported.none_yet",
            "compat.local.none_yet",
            vec![],
        ),
        (
            "rejected",
            "counted",
            "compat.reported.rejected",
            "recovered 3 · failed 2 · neither 1",
            vec!["compat.local.meaning"],
        ),
        ("unknown", "unknown", "-", "-", vec![]),
    ] {
        view.insert("reported".into(), counts(other));
        view.insert("local".into(), counts(here));
        let card = product
            .with_counts(product.for_display(Value::Object(view.clone()), &desktop, Some("en")))
            .into_object()
            .unwrap();
        let Value::Array(rows) = &card["rows"] else {
            panic!()
        };
        let value = |i: usize| pyval::get(&rows[i], "value").unwrap().clone();
        assert_eq!(value(2), Value::from(expected));
        assert_eq!(value(3), Value::from(local));
        assert_eq!(value(6), Value::from("desktop.relay.no_answer"));
        assert_eq!(value(8), Value::from("check.not_found"));
        assert!(card.get("notices").is_none());
        let first = ["desktop.relay_missing", "desktop.agy_missing"];
        assert_eq!(
            card["meanings"],
            Value::Array(first.into_iter().chain(legends).map(Value::from).collect())
        );
    }
}

#[test]
fn desktop_sources_verdicts_and_relay_states() {
    let scratch = setup("states");
    let product = Antigravity::keeping_data_in(&scratch.0).with_rows();
    let mut desktop = running(&scratch.0);
    let view = |desktop: &Desktop, verdict: &str, data: &str, seq: Value| {
        let mut facts = desktop
            .view(scratch.0.to_str().unwrap(), &scratch.0, false)
            .into_object()
            .unwrap();
        facts.insert("compatibility".into(), verdict.into());
        facts.insert(
            "compatibility_data".into(),
            object([("source", data.into()), ("sequence", seq)]),
        );
        let plain = product.for_display(Value::Object(facts), desktop, Some("en"));
        let card = product.with_counts(plain).into_object().unwrap();
        let Value::Array(rows) = &card["rows"] else {
            panic!()
        };
        let facts: Vec<_> = rows
            .iter()
            .map(|r| pyval::get(r, "value").unwrap().clone())
            .collect();
        let Value::Array(lines) = &card["meanings"] else {
            panic!()
        };
        // What to do about the desktop, without the lines that explain the counts.
        let advice = |line: &&Value| !pyval::text(line).unwrap().starts_with("compat.");
        let advice: Vec<_> = lines.iter().filter(advice).cloned().collect();
        (facts, Value::Array(advice))
    };
    for word in [
        "VERIFIED",
        "CHECKED",
        "COMPATIBLE",
        "FAILED_HERE",
        "INCOMPATIBLE",
        "UNKNOWN",
        "verified",
    ] {
        let (row, notes) = view(&desktop, word, "bundled", 5.into());
        let said = if word == "verified" { "UNKNOWN" } else { word };
        assert_eq!(row[1], Value::from("2.3.4 (running app)"));
        assert_eq!(row[4], Value::from(format!("compat.state.{said}")));
        assert_eq!(row[5], Value::from("bundled with this version, #5"));
        assert_eq!(row[6], Value::from("desktop.relay.on"));
        assert_eq!(row[8], Value::from("check.found"));
        assert_eq!(notes, Value::Array(vec![]));
    }
    desktop.source = Executable::DefaultFolder;
    for beat in [RelayStatus::Stale, RelayStatus::Off] {
        desktop.relay = Some(beat);
        let (row, notes) = view(&desktop, "UNKNOWN", "cache", 8.into());
        assert_eq!(row[1], Value::from("2.3.4 (default folder)"));
        assert_eq!(row[5], Value::from("refreshed from GitHub, #8"));
        assert_eq!(row[6], Value::from("desktop.relay.app_closed"));
        assert_eq!(notes, Value::Array(vec![]));
    }
    desktop.home = None;
    desktop.relay = None;
    desktop.source = Executable::NotFound;
    desktop.version = None;
    let (row, _) = view(&desktop, "UNKNOWN", "none", Value::Null);
    assert_eq!(row[0], Value::Null);
    assert_eq!(row[1], Value::from("unknown (not found)"));
    assert_eq!(row[5], Value::from("compat.source.none"));
    assert_eq!(row[6], Value::from("desktop.relay.unknown"));
}

#[test]
fn card_labels_follow_the_published_window_and_real_catalogs() {
    let expected: Vec<_> = include_str!("../../../../../gui/DashboardCompat.cs")
        .lines()
        .filter_map(|line| line.split_once("Fact(facts, S(\""))
        .filter_map(|(_, rest)| rest.split_once('"').map(|(key, _)| key))
        .collect();
    let labels: Vec<_> = car_brand::product_text!(card_labels, "")
        .split_whitespace()
        .collect();
    assert_eq!(labels, expected);
    assert_eq!(labels.len(), 9);
    let scratch = setup("real-card");
    let product = Antigravity::keeping_data_in(&scratch.0).with_rows();
    let desktop = running(&scratch.0);
    let locales = car_words::l10n::available();
    assert_eq!(locales, car_words::l10n::LOCALES);
    for locale in locales {
        let view = desktop.view(scratch.0.to_str().unwrap(), &scratch.0, false);
        let card = product.with_counts(product.for_display(view, &desktop, Some(locale)));
        let Value::Array(rows) = pyval::get(&card, "rows").unwrap() else {
            panic!("missing card")
        };
        let actual: Vec<_> = rows
            .iter()
            .map(|row| pyval::text(pyval::get(row, "label").unwrap()).unwrap())
            .collect();
        assert_eq!(actual, labels, "{locale}");
        let catalog = car_words::l10n::catalog(locale);
        for key in labels.iter().copied().chain([
            "overlay.app_server_unmatched",
            "why.app_server_unmatched",
            "status.recovery_idle",
            "status.not_running",
            "gate.engine_compatible",
            "diag.relay",
            "overview.relay",
            "desktop.relay.unknown",
            "diag.compat_refresh",
            "diag.compat_refreshed",
        ]) {
            assert!(
                catalog.get(key).is_some_and(|word| !word.is_empty()),
                "{locale} {key}"
            );
        }
    }
    assert!(car_brand::names::writes_reason("engine_unavailable"));
    assert!(car_brand::names::writes_reason(
        "app_server_unmatched:named_engine"
    ));
    assert!(car_brand::names::has_compatibility_gate());
    assert_eq!(car_brand::product_text!(relay, ""), "yes");
    assert_eq!(car_brand::product_text!(card_refresh, ""), "yes");
}
