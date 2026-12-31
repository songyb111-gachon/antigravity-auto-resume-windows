//! The three interrupted-install cases from test_bughunt_install.InstallRecord.
use car_installer::{Edition, Flow, look};
use std::fs;

#[test]
fn setup_first_page_after_a_cut_and_on_a_healthy_installation() {
    let root = std::env::temp_dir().join(format!(
        "car-first-page-{}",
        car_platform::random::token_hex(8).unwrap()
    ));
    fs::create_dir(&root).unwrap();
    for (case, record, expected) in [
        (
            "first",
            Some("first stopped off "),
            (false, false, false, false),
        ),
        (
            "change",
            Some("standard running on 9.9.8"),
            (true, true, false, true),
        ),
        ("healthy", None, (true, false, true, true)),
    ] {
        let home = root.join(case);
        let app = home.join("app");
        fs::create_dir_all(&app).unwrap();
        if let Some(text) = record {
            for dir in [&home, &app] {
                fs::write(dir.join(".codex-auto-resume-installing"), text).unwrap();
            }
        }
        let mut facts = look::facts(&home, Edition::Advanced, "9.9.9".into());
        // The previous probe passed these two facts to the window explicitly.
        facts.installed = Some(Edition::Advanced);
        facts.from = "9.9.9".into();
        let flow = Flow::setup(facts, &[]);
        assert_eq!(
            (
                flow.upgrade(),
                flow.edition_change(),
                flow.maintaining,
                flow.answers.sign_in
            ),
            expected,
            "{case}"
        );
    }
    fs::remove_dir_all(root).unwrap();
}
