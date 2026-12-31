use car_bin::{installer_switches, parse_setup};

#[test]
fn only_the_selected_bootstrap_can_spell_edition_consent_as_force() {
    let parse = |line: &str| {
        parse_setup(
            &line
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>(),
        )
    };
    let forced = parse("-Handover another -Edition standard -Force");
    if car_config::names::ID == "antigravity" {
        let consent = parse("-Handover another -Edition standard -AllowEditionChange").unwrap();
        assert_eq!(forced.as_ref(), Ok(&consent));
        assert_eq!(
            installer_switches(&forced.unwrap()),
            ["-Silent", "-AllowEditionChange"]
        );
    } else {
        assert_eq!(
            forced.unwrap_err(),
            "-Force is not a word this program takes"
        );
    }
    for bad in [
        "-Force",
        "-Answers -Force",
        "-Handover another -Forced",
        "-Handover another -Force=1",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}
