use super::*;

fn claim(root: &Path, n: u64) -> PathBuf {
    let suffix = if n == 1 {
        ".claim".into()
    } else {
        format!(".{n}.claim")
    };
    fs::read_dir(root.join("product"))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.to_str().unwrap().ends_with(&suffix))
        .unwrap()
}

#[test]
fn a_torn_close_or_header_blocks_retry() {
    let a = setup("wrong", false);
    let root = &a.scene.root;
    let p = fake(root);
    let cli = Cli::open(&p, &CLOCK, &|_| true).unwrap();
    assert!(prepare(&cli).is_none());
    let path = claim(root, 1);
    let original = fs::read(&path).unwrap();
    fs::write(root.join("mode"), "normal").unwrap();
    for end in [0, 1, original.len() - 1] {
        fs::write(&path, &original[..end]).unwrap();
        assert!(prepare(&cli).is_none());
    }
    assert_eq!(fs::read(root.join("starts")).unwrap(), b"x");
}

#[test]
fn only_proven_empty_attempts_can_retry() {
    let a = setup("early", false);
    let root = &a.scene.root;
    let p = fake(root);
    let allowed = std::cell::Cell::new(true);
    let guard = |_: &Occurrence| allowed.get();
    for (i, (mode, reason)) in [
        ("early", "start"),
        ("wrong", "init"),
        ("held", "recheck"),
        ("cancel", "last-look"),
        ("drop", "discarded"),
        ("abandon", "discarded"),
        ("zero", "pipe"),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(root.join("mode"), mode).unwrap();
        let cli = Cli::open(&p, &CLOCK, &guard).unwrap();
        if matches!(mode, "early" | "wrong" | "held") {
            assert!(prepare(&cli).is_none());
        } else {
            let (_, prepared) = prepare(&cli).unwrap();
            if mode == "abandon" {
                drop(cli);
            } else if mode == "drop" {
                cli.drop_prepared(prepared);
            } else {
                if mode == "zero" {
                    thread::sleep(Duration::from_millis(500));
                }
                allowed.set(mode != "cancel");
                let wire = body(&prepared).0;
                let answer = cli.write_once(prepared, wire.as_bytes());
                assert_eq!(
                    answer,
                    if mode == "zero" {
                        RunAnswer::NoRun
                    } else {
                        RunAnswer::Refused
                    }
                );
                allowed.set(true);
            }
        }
        let n = i as u64 + 1;
        let rec = fs::read_to_string(claim(root, n)).unwrap();
        assert!(
            rec.ends_with(&format!("{MARK}\nattempt {n}\nnot sent {reason}\n")),
            "{rec}"
        );
        assert!(!root.join("received").exists());
    }
    fs::write(root.join("mode"), "normal").unwrap();
    let cli = Cli::open(&p, &CLOCK, &guard).unwrap();
    assert!(prepare_with(&cli, Marker::read(P, &MARK.replace("c3", "a1")).unwrap()).is_none());
    let (stop, prepared) = prepare(&cli).unwrap();
    let (wire, msg) = body(&prepared);
    assert_eq!(
        cli.write_once(prepared, wire.as_bytes()),
        RunAnswer::Accepted
    );
    wait_for(|| cli.proven(&stop, &marker()).holds(|yes| *yes));
    assert!(prepare(&cli).is_none());
    assert_eq!(fs::read_to_string(root.join("received")).unwrap(), msg);
    assert!(
        fs::read_to_string(claim(root, 8))
            .unwrap()
            .ends_with("attempt 8\n")
    );
}
