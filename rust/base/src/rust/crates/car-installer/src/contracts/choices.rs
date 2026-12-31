use super::*;
use Edition::{Advanced, Standard};
use std::fs;

fn replacement(from: Option<Edition>, edition: Edition, accounts: bool) -> Facts {
    Facts {
        installed: from,
        edition,
        accounts,
        version: "2".into(),
        from: "2".into(),
        ..Default::default()
    }
}

#[test]
fn only_the_replacement_with_saved_copies_asks_in_consent_order() {
    let c = Clock::at_moment(Duration::ZERO);
    for (from, to, saved) in [
        (Some(Advanced), Standard, true),
        (Some(Advanced), Standard, false),
        (Some(Standard), Advanced, false),
        (Some(Standard), Advanced, true),
        (Some(Standard), Standard, true),
        (None, Standard, true),
    ] {
        let facts = replacement(from, to, saved);
        let mut w = make(Flow::setup(facts.clone(), &[]));
        let change = from.is_some_and(|old| old != to);
        let offered = car_brand::names::IS_CODEX && change && to == Standard && saved;
        let rows = w.rows(Page::Options);
        let say = |s: &str| w.words.say(&format!("installer.options.{s}"));
        let position = |name: &str| rows.iter().position(|r| r.text == say(name));
        for name in ["saved_accounts", "delete_saved_accounts"] {
            assert_eq!(position(name).is_some(), offered);
        }
        for name in ["installed", "no_admin"] {
            assert_eq!(position(name).is_some(), from.is_none())
        }
        let checks: Vec<_> = rows
            .iter()
            .filter_map(|r| match r.item {
                Item::Check(a @ (Action::Change | Action::DeleteAccounts), tick) => {
                    Some((a, tick, r.text.clone()))
                }
                _ => None,
            })
            .collect();
        let mut expected = vec![];
        if change {
            expected.push((Action::Change, false, say("edition_confirm")))
        }
        if offered {
            expected.push((Action::DeleteAccounts, false, say("delete_saved_accounts")));
            assert!(position("saved_accounts") < position("edition_confirm"));
        }
        assert_eq!(checks, expected);
        let given = [
            "-AllowEditionChange",
            "-DeleteSavedAccounts",
            "-DeleteSavedAccounts",
            "-Silent",
        ];
        let preset = Flow::setup(facts, &given);
        assert!(preset.answers.delete_accounts && preset.answers.change);
        let shown = make(preset.clone()).rows(Page::Options);
        assert_eq!(
            shown
                .iter()
                .any(|r| matches!(r.item, Item::Check(Action::DeleteAccounts, true))),
            offered
        );
        assert_eq!(
            shown
                .iter()
                .any(|r| matches!(r.item, Item::Check(Action::Change, true))),
            change
        );
        let mut args = vec![];
        if change {
            args.push("-AllowEditionChange")
        }
        if offered {
            args.push("-DeleteSavedAccounts")
        }
        args.push("-Silent");
        assert_eq!(preset.switches(&given), args);
        if offered {
            w.press(Action::Forward, &c);
            w.press(Action::Change, &c);
            let mut answers = w.flow.answers.clone();
            for tick in [true, false] {
                w.press(Action::DeleteAccounts, &c);
                answers.delete_accounts = tick;
                assert_eq!(w.flow.answers, answers);
                assert_eq!(w.flow.switches(&[]), args);
                let mut f = preset.clone();
                f.answers.delete_accounts = tick;
                assert_eq!(f.switches(&given), args);
                if tick {
                    args.remove(1);
                }
            }
        }
    }
}

#[test]
fn only_an_explicit_off_note_skips_sign_in() {
    for note in [None, Some("on"), Some("unknown"), Some("off")] {
        let mut facts = Facts::default();
        facts.kept(note.map(str::as_bytes), None, false);
        let w = make(Flow::setup(facts, &[]));
        let on = note != Some("off");
        assert!(
            w.rows(Page::Options)
                .iter()
                .any(|r| matches!(r.item,Item::Check(Action::SignIn,t) if t==on))
        );
        assert_eq!(
            w.flow.switches(&[]).iter().any(|a| a == "-SkipStartup"),
            !on
        );
    }
}

#[test]
fn saved_options_need_both_records_and_a_fresh_setup() {
    let temp = scratch("choices");
    for (n, (note, state)) in [
        ("advanced", "file"),
        ("advanced", "dir"),
        ("advanced", ""),
        ("Advanced", "file"),
        ("standard", "dir"),
        ("dir", "dir"),
        ("", "file"),
    ]
    .into_iter()
    .enumerate()
    {
        let root = temp.path.join(n.to_string());
        let config = root.join("config");
        fs::create_dir_all(&config).unwrap();
        for (path, value) in [("edition-left.txt", note), ("advanced", state)] {
            match value {
                "" => (),
                "dir" => fs::create_dir(config.join(path)).unwrap(),
                _ => fs::write(config.join(path), value).unwrap(),
            }
        }
        let kept = note == "advanced" && !state.is_empty();
        for edition in [Advanced, Standard] {
            let facts = look::facts(&root, edition, "2".into());
            assert_eq!(facts.choices_left, kept);
            let w = make(Flow::setup(facts, &[]));
            let pairs = w
                .rows(Page::Options)
                .into_iter()
                .filter_map(|r| match r.item {
                    Item::Pair(help) => Some(help),
                    _ => None,
                })
                .collect::<Vec<_>>();
            for (key, yes) in [("advanced_help", !kept), ("advanced_help_kept", kept)] {
                assert_eq!(
                    pairs.contains(&w.words.say(&format!("installer.options.{key}"))),
                    edition == Advanced && yes
                );
            }
        }
        let package = root.join("app/src").join(look::ADVANCED_PACKAGE);
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("__init__.py"), "").unwrap();
        let f = Flow::setup(look::facts(&root, Advanced, "2".into()), &[]);
        assert_eq!(f.facts.choices_left, kept);
        assert!(!f.choices_come_back());
    }
}

#[test]
fn explicit_removal_and_maintenance_start_with_the_requested_choices() {
    let c = Clock::at_moment(Duration::ZERO);
    let same = replacement(Some(Standard), Standard, false);
    for purge in [false, true] {
        let mut args = vec!["-Uninstall"];
        if purge {
            args.push("-Purge")
        }
        let w = make(Flow::setup(same.clone(), &args));
        assert_eq!(w.page, Page::Confirm);
        sheets::header(&w, State::Idle);
        assert!(
            w.rows(w.page)
                .iter()
                .any(|r| matches!(r.item,Item::Check(Action::Purge,t) if t==purge))
        );
        args.push("-Silent");
        assert_eq!(w.flow.switches(&[]), args);
    }
    for (old, edition) in [
        ("1", Standard),
        ("", Standard),
        ("2", Advanced),
        ("2", Standard),
    ] {
        let mut w = make(Flow::setup(
            Facts {
                from: old.into(),
                edition,
                ..same.clone()
            },
            &[],
        ));
        if old != "2" || edition != Standard {
            assert_eq!(w.page, Page::Welcome);
            continue;
        }
        assert_eq!(w.page, Page::Maintain);
        let radio = w
            .rows(w.page)
            .into_iter()
            .filter_map(|r| match r.item {
                Item::Choice(a, _) => Some(a),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(radio, [Action::Repair, Action::Remove]);
        for (action, key) in [
            (None, "installer.maintain.repair"),
            (Some(Action::Remove), "installer.next"),
            (Some(Action::Repair), "installer.maintain.repair"),
        ] {
            if let Some(a) = action {
                w.press(a, &c);
            }
            assert_eq!(w.buttons()[0], (Action::Forward, w.words.say(key)));
            assert_eq!(w.flow.repair(), action != Some(Action::Remove));
        }
        assert_eq!(w.press(Action::Forward, &c), Effect::Start);
        w.ended(&c, 0, false);
        assert_eq!(
            w.rows(Page::Finish)[0].text,
            w.words.fill("installer.done.repaired", &[("version", "2")])
        );
    }
}
