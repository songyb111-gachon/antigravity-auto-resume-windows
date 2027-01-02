//! --setup-progress opens only the progress page. The bootstrap remains
//! the installer and sends an explicit end record over standard input.
use crate::{Flow, carrier, lines, live, look, window::Window};
use std::{
    io::{self, BufRead},
    path::Path,
};

fn relay(reader: impl BufRead, from: &str, to: &str, mut hear: impl FnMut(&str)) -> i32 {
    let mut first = true;
    let stream = reader.split(b'\n').map(|part| {
        part.map(|bytes| {
            let s = String::from_utf8_lossy(&bytes);
            let s = if std::mem::take(&mut first) {
                s.trim_start_matches('\u{feff}')
            } else {
                &s
            };
            s.trim_end_matches('\r').to_string()
        })
    });
    let ended = lines::relay(stream, &mut hear);
    hear(&lines::handover_line(from, to, ended));
    ended
}
pub fn run(kind: &str) -> i32 {
    let Ok(exe) = std::env::current_exe() else {
        return 1;
    };
    let Some(dir) = exe.parent() else { return 1 };
    let home = carrier::home();
    let Some(flow) = flow(dir, &home, kind) else {
        return 1;
    };
    let words = look::Look::read(&home).words(false);
    live::present(Window::new(flow, words), |f, updates| {
        relay(io::stdin().lock(), &f.facts.from, &f.facts.version, |s| {
            updates.line(s)
        })
    })
    .map_or(1, |end| end.code.unwrap_or(0))
}
fn flow(dir: &Path, home: &Path, kind: &str) -> Option<Flow> {
    let app = dir.join(car_brand::names::APP_DIR);
    Flow::handover(
        look::installed(home, look::edition(&app), look::version(&app)),
        kind,
    )
}

#[test]
fn explicit_end_missing_end_and_malformed_end() {
    for (input, code) in [
        ("line\r\ncodex-auto-resume-setup: ended 19\r\nignored", 19),
        ("line\n", 1),
        ("line\ncodex-auto-resume-setup: ended bad", 1),
    ] {
        let input = input.replace(
            "codex-auto-resume-setup: ended ",
            car_brand::names::SETUP_END,
        );
        let mut heard = Vec::new();
        assert_eq!(
            relay(input.as_bytes(), "", "1", |s| heard.push(s.to_owned())),
            code
        );
        assert_eq!(
            heard,
            vec!["line".to_owned(), format!("update: handover - 1 {code}")]
        );
    }
}
#[test]
fn the_installation_there_is_named_even_where_a_removal_was_interrupted() {
    use crate::{Edition, Mode};
    let dir = crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-hand-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let (home, payload) = (dir.path.join("home"), dir.path.join("payload"));
    for (root, version) in [(&home, "0.6.26"), (&payload, "0.6.29")] {
        let plugin = root.join("app").join(car_brand::names::MANIFEST_PATH);
        std::fs::create_dir_all(plugin.parent().unwrap()).unwrap();
        let text = format!(r#"{{"version":"{version}"}}"#);
        std::fs::write(plugin, text).unwrap();
    }
    std::fs::write(home.join(car_brand::names::REMOVING), "").unwrap();
    for (kind, another) in [("update", false), ("another", true), ("install", true)] {
        let f = flow(&payload, &home, kind).unwrap();
        assert_eq!((f.mode, f.another, f.relay), (Mode::Update, another, true));
        assert_eq!(
            (f.facts.from.as_str(), f.facts.version.as_str()),
            ("0.6.26", "0.6.29")
        );
        assert_eq!(f.facts.installed, Some(Edition::Standard));
    }
    assert!(flow(&payload, &home, "later").is_none());
    std::fs::remove_dir_all(home.join("app")).unwrap();
    let f = flow(&payload, &home, "install").unwrap();
    assert!(f.facts.from.is_empty() && f.facts.installed.is_none());
}

#[test]
fn the_wire_preserves_indentation_versions_and_only_lines_before_the_end() {
    #[path = "../../car-brand/tests/data/spelled.rs"]
    mod spelled;
    let sender = spelled::spelled(
        include_str!("../../car-bin/src/handed.rs"),
        car_brand::names::THIS.entries(),
    );
    for declaration in [
        r#"pub const PROGRESS_SWITCH: &str = "--setup-progress";"#,
        &format!(
            "pub const PROGRESS_END: &str = {:?};",
            car_brand::names::SETUP_END
        ),
        &format!(
            "pub const PROGRESS_LINES: &str = {:?};",
            car_brand::names::ENV_PROGRESS_LINES
        ),
    ] {
        assert!(sender.lines().any(|s| s.trim() == declaration));
    }
    assert_eq!(
        crate::progress::VARIABLE,
        car_brand::names::ENV_PROGRESS_LINES
    );
    #[cfg(not(car_product_file))]
    {
        let script = include_str!("../../../../../scripts/bootstrap.ps1");
        assert!(
            script.find("Ok ('Archive contents verified").unwrap()
                < script
                    .find("$byDashboard = Request-DashboardStart")
                    .unwrap()
        );
    }
    for (input, code, expected) in [
        (
            "Codex Auto Resume\r\n  progress: files 1/4\r\n  Copying the program files into place\r\ncodex-auto-resume-setup: ended 0\r\nignored",
            0,
            vec![
                "Codex Auto Resume",
                "  progress: files 1/4",
                "  Copying the program files into place",
                "update: handover 0.6.26 0.6.27 0",
            ],
        ),
        (
            "  [!]  It did not finish\ncodex-auto-resume-setup: ended 9\nignored",
            9,
            vec![
                "  [!]  It did not finish",
                "update: handover 0.6.26 0.6.27 9",
            ],
        ),
    ] {
        let input = input.replace(
            "codex-auto-resume-setup: ended ",
            car_brand::names::SETUP_END,
        );
        let mut heard = Vec::new();
        assert_eq!(
            relay(input.as_bytes(), "0.6.26", "0.6.27", |line| heard
                .push(line.to_owned())),
            code
        );
        assert_eq!(heard, expected);
    }
}
