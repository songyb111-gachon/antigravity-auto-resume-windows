//! The released theme tests' input and output pairs, including invalid and repeated switches.
use super::*;

#[test]
fn only_valid_fields_travel_to_the_replacement() {
    let read = |args: &[&str]| {
        let mut got = Request::default();
        for arg in args {
            got.take(arg);
        }
        got
    };
    assert_eq!(read(&[]), Request::default());
    assert_eq!(
        read(&["C:\\app\\CodexAutoResumeSettings.exe"]),
        Request::default()
    );
    assert_eq!(
        read(&["--settings"]),
        Request {
            page: Some("settings".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--page=pending", "--section=appearance"]),
        Request {
            page: Some("pending".into()),
            section: Some("appearance".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--page=nowhere", "--section=../../x"]),
        Request::default()
    );
    assert_eq!(
        read(&["--page=Settings", "--section=General"]),
        Request::default()
    );
    assert_eq!(
        read(&["--theme=dark"]),
        Request {
            theme: Some("dark".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--theme=system", "--theme=light"]),
        Request {
            theme: Some("light".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--theme=contrast", "--theme=Dark", "--theme="]),
        Request::default()
    );
    assert_eq!(
        read(&["--bounds=10,20,1000,600"]),
        Request {
            bounds: Some(Pixels::new(10, 20, 1000, 600)),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--bounds=-1920,-8,1500,900", "--maximized"]),
        Request {
            bounds: Some(Pixels::new(-1920, -8, 1500, 900)),
            maximized: true,
            ..Default::default()
        }
    );
    assert_eq!(read(&["--bounds=10,20,1000"]), Request::default());
    assert_eq!(read(&["--bounds=10,20,0,600"]), Request::default());
    assert_eq!(read(&["--bounds=10,20,1000,600,5"]), Request::default());
    assert_eq!(read(&["--bounds=1e3,20,1000,600"]), Request::default());
    assert_eq!(read(&["--bounds= 10,20,1000,600"]), Request::default());
    assert_eq!(read(&["--bounds=10,20,+1000,600"]), Request::default());
    assert_eq!(read(&["--bounds=99999,20,1000,600"]), Request::default());
    assert_eq!(read(&["--bounds=10,20,1000,40000"]), Request::default());
    assert_eq!(read(&["--bounds=--10,20,1000,600"]), Request::default());
    assert_eq!(
        read(&["--reopened=1"]),
        Request {
            generation: 1,
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--reopened=9"]),
        Request {
            generation: 9,
            ..Default::default()
        }
    );
    assert_eq!(read(&["--reopened=0"]), Request::default());
    assert_eq!(read(&["--reopened=10"]), Request::default());
    assert_eq!(read(&["--reopened=x"]), Request::default());
    assert_eq!(
        read(&["--Maximized", "maximized", "-maximized"]),
        Request::default()
    );
    assert_eq!(read(&["--page=history --theme=dark"]), Request::default());
    assert_eq!(
        read(&["--frame=7,0,7,7"]),
        Request {
            frame: [7, 0, 7, 7],
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--frame=11,0,11,11", "--frame=bogus"]),
        Request {
            frame: [11, 0, 11, 11],
            ..Default::default()
        }
    );
    assert_eq!(read(&["--frame=0,0,0,0"]), Request::default());
    assert_eq!(read(&["--frame=-1,0,7,7"]), Request::default());
    assert_eq!(read(&["--frame=100,0,7,7"]), Request::default());
    assert_eq!(read(&["--frame=7,0,7"]), Request::default());
    assert_eq!(read(&["--frame=7, 0,7,7"]), Request::default());
    assert_eq!(
        read(&["--focus=save"]),
        Request {
            focus: Some("save".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--focus=page.history", "--focus=section.appearance"]),
        Request {
            focus: Some("section.appearance".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--focus=setting.theme"]),
        Request {
            focus: Some("setting.theme".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--focus=setting.__startup"]),
        Request {
            focus: Some("setting.__startup".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--focus=start", "--focus=close"]),
        Request {
            focus: Some("close".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&[
            "--focus=Save",
            "--focus=page.nowhere",
            "--focus=section.",
            "--focus=setting.",
            "--focus=setting.Theme",
            "--focus=setting.a-b",
            "--focus=setting.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "--focus=",
            "--focus=save "
        ]),
        Request::default()
    );
    assert_eq!(
        read(&["--design=classic"]),
        Request {
            design: Some("classic".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--design=plain", "--design=still"]),
        Request {
            design: Some("plain".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&["--design=soft", "--theme=dark"]),
        Request {
            design: Some("soft".into()),
            theme: Some("dark".into()),
            ..Default::default()
        }
    );
    assert_eq!(
        read(&[
            "--design=Classic",
            "--design=",
            "--design=bogus",
            "--design=soft ",
            "--design= plain",
            "--Design=plain"
        ]),
        Request::default()
    );
    let round_trip = |request: Request, expected: Request| {
        let args = request.arguments(&[], false, false);
        let mut parsed = Request::default();
        for arg in args {
            assert!(!arg.contains(['"', ' ']) && parsed.take(&arg), "{arg}");
        }
        assert_eq!(parsed, expected);
    };
    round_trip(
        Request {
            page: Some("settings".into()),
            section: Some("appearance".into()),
            bounds: Some(Pixels::new(120, 80, 1500, 900)),
            maximized: false,
            theme: Some("dark".into()),
            design: Some("classic".into()),
            generation: 1,
            frame: [7, 0, 7, 7],
            focus: Some("save".into()),
            ..Default::default()
        },
        Request {
            page: Some("settings".into()),
            section: Some("appearance".into()),
            bounds: Some(Pixels::new(120, 80, 1500, 900)),
            theme: Some("dark".into()),
            design: Some("classic".into()),
            generation: 1,
            frame: [7, 0, 7, 7],
            focus: Some("save".into()),
            ..Default::default()
        },
    );
    round_trip(
        Request {
            page: Some("pending".into()),
            section: Some("general".into()),
            bounds: Some(Pixels::new(-1920, -8, 1000, 600)),
            maximized: true,
            theme: Some("system".into()),
            design: Some("plain".into()),
            generation: 2,
            frame: [11, 0, 11, 11],
            focus: Some("page.pending".into()),
            ..Default::default()
        },
        Request {
            page: Some("pending".into()),
            section: Some("general".into()),
            bounds: Some(Pixels::new(-1920, -8, 1000, 600)),
            maximized: true,
            theme: Some("system".into()),
            design: Some("plain".into()),
            generation: 2,
            frame: [11, 0, 11, 11],
            focus: Some("page.pending".into()),
            ..Default::default()
        },
    );
    round_trip(
        Request {
            page: Some("overview".into()),
            section: Some("nowhere".into()),
            bounds: Some(Pixels::new(0, 0, 1000, 600)),
            maximized: false,
            theme: Some("Dark".into()),
            design: Some("Plain".into()),
            generation: 0,
            frame: [0, 0, 0, 0],
            focus: Some("setting.theme".into()),
            ..Default::default()
        },
        Request {
            page: Some("overview".into()),
            bounds: Some(Pixels::new(0, 0, 1000, 600)),
            theme: Some("system".into()),
            design: Some("soft".into()),
            generation: 1,
            focus: Some("setting.theme".into()),
            ..Default::default()
        },
    );
    round_trip(
        Request {
            page: Some("nowhere".into()),
            section: Some("continuation".into()),
            bounds: Some(Pixels::new(99999, 0, 1000, 600)),
            maximized: false,
            theme: Some("light".into()),
            generation: 12,
            frame: [100, 0, 7, 7],
            focus: Some("Save".into()),
            ..Default::default()
        },
        Request {
            section: Some("continuation".into()),
            theme: Some("light".into()),
            design: Some("soft".into()),
            generation: 9,
            ..Default::default()
        },
    );
}

#[test]
fn snapped_windows_keep_the_visible_frame_inside_the_work_area() {
    for (want, area, minimum, frame, expected) in [
        (
            Pixels::new(100, 100, 1000, 600),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [0, 0, 0, 0],
            Pixels::new(100, 100, 1000, 600),
        ),
        (
            Pixels::new(1500, 800, 1000, 600),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [0, 0, 0, 0],
            Pixels::new(920, 440, 1000, 600),
        ),
        (
            Pixels::new(-500, -50, 1000, 600),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [0, 0, 0, 0],
            Pixels::new(0, 0, 1000, 600),
        ),
        (
            Pixels::new(100, 100, 3000, 2000),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [0, 0, 0, 0],
            Pixels::new(0, 0, 1920, 1040),
        ),
        (
            Pixels::new(100, 100, 300, 200),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [0, 0, 0, 0],
            Pixels::new(100, 100, 800, 420),
        ),
        (
            Pixels::new(-1800, 50, 1000, 600),
            Pixels::new(-1920, 0, 1920, 1080),
            (800, 420),
            [0, 0, 0, 0],
            Pixels::new(-1800, 50, 1000, 600),
        ),
        (
            Pixels::new(-7, 0, 974, 1047),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [7, 0, 7, 7],
            Pixels::new(-7, 0, 974, 1047),
        ),
        (
            Pixels::new(949, 0, 982, 1051),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [11, 0, 11, 11],
            Pixels::new(949, 0, 982, 1051),
        ),
        (
            Pixels::new(-9, 0, 1522, 2097),
            Pixels::new(0, 0, 3840, 2088),
            (1200, 630),
            [9, 0, 9, 9],
            Pixels::new(-9, 0, 1522, 2097),
        ),
        (
            Pixels::new(-7, 433, 1014, 614),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [7, 0, 7, 7],
            Pixels::new(-7, 433, 1014, 614),
        ),
        (
            Pixels::new(-7, -7, 1934, 1054),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [7, 0, 7, 7],
            Pixels::new(-7, 0, 1934, 1047),
        ),
        (
            Pixels::new(-300, 0, 974, 600),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [7, 0, 7, 7],
            Pixels::new(-7, 0, 974, 600),
        ),
        (
            Pixels::new(100, 100, 300, 200),
            Pixels::new(0, 0, 1920, 1040),
            (800, 420),
            [7, 0, 7, 7],
            Pixels::new(100, 100, 800, 420),
        ),
    ] {
        assert_eq!(place(want, area, minimum, frame), expected);
    }
}

#[test]
fn a_new_look_waits_for_edits_and_reopens_at_most_twice() {
    use Decision::*;
    let look = |names: [&str; 3]| {
        let [language, theme, design] = names.map(|v| (!v.is_empty()).then(|| v.to_owned()));
        Look {
            language,
            theme,
            design,
        }
    };
    for (before, after, dirty, first, generation, expected) in [
        (
            ["en", "light", "soft"],
            ["en", "light", "soft"],
            false,
            false,
            0,
            Keep,
        ),
        (
            ["en", "light", "soft"],
            ["en", "light", "soft"],
            true,
            true,
            5,
            Keep,
        ),
        (
            ["en", "light", "soft"],
            ["ko", "light", "soft"],
            false,
            false,
            0,
            Reopen,
        ),
        (
            ["en", "light", "soft"],
            ["en", "dark", "soft"],
            false,
            false,
            0,
            Reopen,
        ),
        (
            ["en", "light", "soft"],
            ["en", "contrast", "soft"],
            false,
            false,
            0,
            Reopen,
        ),
        (
            ["en", "contrast", "soft"],
            ["en", "light", "soft"],
            false,
            false,
            0,
            Reopen,
        ),
        (
            ["system", "dark", "soft"],
            ["en", "dark", "soft"],
            false,
            false,
            0,
            Reopen,
        ),
        (
            ["en", "light", "soft"],
            ["ko", "dark", "soft"],
            true,
            false,
            0,
            AfterSave,
        ),
        (
            ["en", "light", "soft"],
            ["en", "dark", "soft"],
            true,
            true,
            0,
            AfterSave,
        ),
        (
            ["en", "light", "soft"],
            ["en", "dark", "soft"],
            false,
            true,
            0,
            Reopen,
        ),
        (
            ["en", "light", "soft"],
            ["en", "dark", "soft"],
            false,
            true,
            1,
            Reopen,
        ),
        (
            ["en", "light", "soft"],
            ["en", "dark", "soft"],
            false,
            true,
            2,
            Adopt,
        ),
        (
            ["en", "light", "soft"],
            ["en", "dark", "soft"],
            false,
            true,
            9,
            Adopt,
        ),
        (
            ["en", "light", "soft"],
            ["en", "dark", "soft"],
            false,
            false,
            9,
            Reopen,
        ),
        (
            ["", "light", "soft"],
            ["ko", "light", "soft"],
            false,
            false,
            0,
            Keep,
        ),
        (
            ["en", "", "soft"],
            ["en", "dark", "soft"],
            false,
            false,
            0,
            Keep,
        ),
        (
            ["en", "light", "soft"],
            ["", "", "soft"],
            false,
            false,
            0,
            Keep,
        ),
        (
            ["en", "light", "soft"],
            ["en", "light", "classic"],
            false,
            false,
            0,
            Reopen,
        ),
        (
            ["en", "dark", "plain"],
            ["en", "dark", "soft"],
            false,
            false,
            0,
            Reopen,
        ),
        (
            ["en", "light", "classic"],
            ["en", "light", "classic"],
            true,
            true,
            5,
            Keep,
        ),
        (
            ["en", "light", "soft"],
            ["en", "light", "plain"],
            true,
            false,
            0,
            AfterSave,
        ),
        (
            ["en", "light", "soft"],
            ["en", "light", "classic"],
            false,
            true,
            0,
            Reopen,
        ),
        (
            ["en", "light", "soft"],
            ["en", "light", "classic"],
            false,
            true,
            1,
            Reopen,
        ),
        (
            ["en", "light", "soft"],
            ["en", "light", "classic"],
            false,
            true,
            2,
            Adopt,
        ),
        (
            ["en", "light", "soft"],
            ["en", "light", "classic"],
            false,
            true,
            9,
            Adopt,
        ),
        (
            ["en", "light", "soft"],
            ["en", "light", ""],
            false,
            false,
            0,
            Keep,
        ),
        (
            ["en", "light", ""],
            ["en", "light", "plain"],
            false,
            false,
            0,
            Keep,
        ),
    ] {
        let check = Check {
            opened: look(before),
            dirty,
            generation,
            ..Default::default()
        };
        assert_eq!(
            check.look(&look(after), first),
            expected,
            "{before:?} to {after:?}, {generation}"
        );
    }
    let mut check = Check {
        opened: look(["en", "light", "soft"]),
        ..Default::default()
    };
    for holds in [0, 1, 2, 1, 0, 0] {
        check.holds = holds;
        assert_eq!(
            check.look(&look(["en", "dark", "soft"]), false),
            if holds == 0 { Reopen } else { Defer }
        );
    }
}
