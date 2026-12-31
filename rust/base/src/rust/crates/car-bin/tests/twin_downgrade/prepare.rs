//! Exercise the installed role without a Codex installation or any history.
use super::*;

fn fixture(name: &str, check: impl FnOnce(&Path, &dyn Fn() -> i32, &dyn Fn() -> (i32, String))) {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let home = fresh(&guards("downgrade"), name);
    let here = text(&home);
    let asked = machine(
        Knobs::new(),
        Recording::new(),
        car_watcher::api::null,
        &[
            ("CODEX_AUTO_RESUME_PLUGIN_HOME", &here),
            ("CODEX_HOME", &text(&home.join("no-history"))),
        ],
    );
    let ready = || {
        let mut io = car_bin::cli::Io {
            out: &mut Vec::new(),
            err: &mut Vec::new(),
            silent: false,
        };
        car_bin::roles::dispatch(
            &asked,
            &[],
            &["prepare-change".into(), "older".into()],
            &mut io,
            &mut std::io::empty(),
        )
    };
    let convert = || {
        let (code, out, _) = cli(
            &asked,
            &[
                "--quiet",
                "--home",
                &here,
                "downgrade-state",
                "--to",
                "3",
                "--stop-watcher",
            ],
        );
        (code, out.trim().to_owned())
    };
    // An arbitrary fresh folder is still not an installation. The CLI creates
    // log and config folders there, but those alone cannot vouch for a pick.
    assert_eq!(convert(), (1, "downgrade: failed".into()));
    assert!(asked.paths(Some(&here)).unwrap().claim_home());
    check(&home.join("config"), &ready, &convert);
}

#[test]
fn only_live_uncertain_claims_need_the_queue_and_history() {
    fixture("expired", |state, ready, _| {
        let store = car_store::Store::open(state, Knobs::new().links()).unwrap();
        for n in 0..33 {
            waits(&store, &format!("{n:064x}"), n, f64::from(n));
        }
        drop(store);
        let db = car_store::session::connect(&state.join("state.sqlite")).unwrap();
        assert_eq!(
            db.execute(
                r#"UPDATE interruptions SET state='submission_unknown', submitted_at=1,
            queue_id=NULL, gate_eval='{"words_hash":"digest"}'"#,
                []
            )
            .unwrap(),
            33
        );
        drop(car_store::Store::open(state, Knobs::new().links()).unwrap());
        assert_eq!(ready(), 0);
        assert_eq!(
            db.execute(
                "UPDATE interruptions SET submitted_at=? WHERE interruption_id=?",
                (car_store::session::wall_clock(), format!("{:064x}", 1))
            )
            .unwrap(),
            1
        );
        assert_eq!(ready(), 1);
    });
}

#[test]
fn no_state_needs_no_conversion_but_an_unreadable_state_is_not_absent() {
    fixture("absent", |state, ready, convert| {
        let db = state.join("state.sqlite");
        assert!(!db.exists());
        assert_eq!(ready(), 0);
        assert_eq!(convert(), (0, "downgrade: nothing".into()));
        assert!(!db.exists());
        let receipts = state.join("usage-answers.sqlite");
        drop(car_store::session::connect(&receipts).unwrap());
        assert_eq!(ready(), 0);
        assert_eq!(convert(), (0, "downgrade: nothing".into()));
        std::fs::create_dir(&db).unwrap();
        assert_eq!(convert(), (1, "downgrade: failed".into()));
        std::fs::remove_dir(&db).unwrap();
        std::fs::write(&db, b"broken").unwrap();
        assert_eq!(convert(), (1, "downgrade: failed".into()));
        std::fs::rename(&db, state.join("unreadable")).unwrap();
        std::fs::create_dir_all(state.join("advanced")).unwrap();
        std::fs::write(state.join("advanced").join("advanced.sqlite"), b"broken").unwrap();
        assert_eq!(convert(), (1, "downgrade: failed".into()));
    });
}
