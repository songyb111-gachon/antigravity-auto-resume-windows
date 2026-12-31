//! The account cards: test_advanced_account_card_findings, _autoswitch_security, _page_account, _page_account_meters,
//! _page_account_switch, _page_accounts and _page_full_email.
use super::*;

const SAVED: Key = "advanced-accounts";
const NOW: Key = "advanced-account";
const SWITCH: &str = "account_switch";
const AUTO: &str = "account_auto_switch";
const TWO: &str = r#"{"done":true,"store":"usable","offered":true,"profiles":[{"id":"p1","mask":"a***","state":"ready"},{"id":"p2","mask":"b***","state":"exhausted"}]}"#;

fn saved(id: &str, state: &str, card: &str) -> Features {
    feature(id, state, &[(SAVED, card)])
}
fn ready(f: &mut Features, k: Key) -> Option<Ability> {
    look(f, &Data::default()).button(k)
}

/// Codex signed out: an account can be added all the same, and the card says why the one in use cannot be saved.
#[test]
fn with_no_sign_in_file_an_account_can_be_added_and_none_saved() {
    let c = catalog();
    let mut f = saved(AUTO, "armed", r#"{"done":true,"store":"no_file"}"#);
    let l = look(&mut f, &Data::default());
    assert!(l.says(&c.w("accounts.no_file")) && l.says(&c.w("accounts.none")));
    assert_eq!(l.button("accounts.add"), Some(Ability::Ready));
    assert_eq!(l.button("accounts.save"), Some(Ability::Off));
    assert!(press(&mut f, "accounts.save").is_empty());
    let sent = agreed(&mut f, "accounts.add", &c.w("confirm.accounts_add"));
    assert_eq!(sent, call_of("advanced-accounts-add", "{}"));
    let told = send(
        &mut f,
        &Data::default(),
        reply("advanced-accounts-add", r#"{"refusal":"accounts_held"}"#),
    );
    assert_eq!(asked(told), c.w("refused.accounts_held"));
    for (store, says) in [
        ("unreadable", "accounts.unreadable"),
        ("keyring", "accounts.not_file"),
    ] {
        let card = format!(r#"{{"done":true,"store":"{store}"}}"#);
        let mut f = saved(AUTO, "armed", &card);
        assert!(look(&mut f, &Data::default()).says(&c.w(says)));
        assert_eq!(ready(&mut f, "accounts.add"), Some(Ability::Off));
        assert!(press(&mut f, "accounts.add").is_empty());
    }
}

/// Every command with its own question and exactly what it names.
#[test]
fn each_command_of_the_saved_accounts_asks_and_sends_its_own() {
    let c = catalog();
    let mut f = saved(AUTO, "armed", TWO);
    look(&mut f, &Data::default());
    assert_eq!(
        calls(press(&mut f, "accounts.read")),
        [call_of("advanced-accounts-read", "{}")]
    );
    let mut f = saved(AUTO, "armed", TWO);
    look(&mut f, &Data::default());
    assert_eq!(
        agreed(&mut f, "accounts.save", &c.w("confirm.accounts_save")),
        call_of("advanced-accounts-save", "{}")
    );
    for (raw, note, told) in [
        (r#"{"done":true,"saved":true}"#, "done.accounts_saved", None),
        (r#"{"done":true}"#, "", Some("refused.accounts_not_saved")),
    ] {
        let mut f = saved(AUTO, "armed", TWO);
        look(&mut f, &Data::default());
        agreed(&mut f, "accounts.save", &c.w("confirm.accounts_save"));
        let out = send(
            &mut f,
            &Data::default(),
            reply("advanced-accounts-save", raw),
        );
        assert_eq!(
            f.note,
            if note.is_empty() {
                String::new()
            } else {
                c.w(note)
            }
        );
        if let Some(key) = told {
            assert_eq!(asked(out), c.w(key));
        }
    }
    let mut f = saved(AUTO, "armed", TWO);
    look(&mut f, &Data::default());
    assert_eq!(
        agreed(
            &mut f,
            "accounts.delete_all",
            &c.w("confirm.accounts_delete_all")
        ),
        call_of("advanced-accounts-delete", r#"{"all":true}"#)
    );
    let mut f = saved(SWITCH, "armed", TWO);
    look(&mut f, &Data::default());
    let question = c.fill("confirm.accounts_switch", "account", "b***");
    assert_eq!(
        agreed(&mut f, "switch.1", &question),
        call_of("advanced-accounts-switch", r#"{"id":"p2"}"#)
    );
    // While one is being read, or was a moment ago, it is not read again.
    for more in [r#""read_state":"reading""#, r#""read_next_at":1e12"#] {
        let card = TWO.replacen("\"done\":true", &format!("\"done\":true,{more}"), 1);
        let mut f = saved(AUTO, "armed", &card);
        assert_eq!(ready(&mut f, "accounts.read"), Some(Ability::Off));
        assert!(press(&mut f, "accounts.read").is_empty());
    }
}

/// Turned off, what was saved can still be deleted, wherever Codex keeps its sign-in; nothing else is offered.
#[test]
fn saved_accounts_can_be_deleted_while_it_is_off() {
    let c = catalog();
    let card = r#"{"done":true,"profiles":[{"id":"p1","mask":"a***","state":"ready"},{"id":"p2","mask":"b***","state":"damaged"}]}"#;
    let mut f = saved(AUTO, "off", card);
    let l = look(&mut f, &Data::default());
    for k in ["accounts.add", "accounts.save", "accounts.read"] {
        assert_eq!(l.button(k), None, "{k}");
        assert!(press(&mut f, k).is_empty());
    }
    assert_eq!(
        l.button("accounts.delete"),
        Some(Ability::Off),
        "none ticked"
    );
    assert_eq!(l.button("accounts.delete_all"), Some(Ability::Ready));
    press(&mut f, "profile.1");
    assert_eq!(ready(&mut f, "accounts.delete"), Some(Ability::Ready));
    let question = c.fill("confirm.accounts_delete", "n", 1);
    assert_eq!(
        agreed(&mut f, "accounts.delete", &question),
        call_of("advanced-accounts-delete", r#"{"id":"p2"}"#)
    );
    // Off and nothing saved: no card.
    let mut f = saved(AUTO, "off", r#"{"done":true}"#);
    assert!(!look(&mut f, &Data::default()).says(&c.w("accounts.title")));
}

/// Switch to this account: for another one that is ready or at its limit, where this Codex was measured for it; under the
/// account's own meters; and not while the accounts are elsewhere or a switch is under way.
#[test]
fn switch_to_this_account_is_offered_for_those_that_can_be_and_stands_under_their_meters() {
    let card = |offered: bool, store: &str, more: &str| {
        let row = |id: &str, state: &str, used: bool| {
            format!(
                r#"{{"id":"{id}","mask":"{id}","state":"{state}","in_use":{used},"five_hour":{{"used":10}},"weekly":{{"used":20}}}}"#
            )
        };
        format!(
            r#"{{"done":true,"offered":{offered},"store":"{store}"{more},"profiles":[{},{},{},{},{}]}}"#,
            row("used", "ready", true),
            row("ready", "ready", false),
            row("limit", "exhausted", false),
            row("again", "needs_sign_in", false),
            row("broken", "damaged", false),
        )
    };
    let switches = |l: &Look| {
        let of = |b: &&(Key, String, Ability)| b.0.starts_with("switch.");
        let found = l.buttons.iter().filter(of);
        found.map(|b| (b.0, b.2)).collect::<Vec<_>>()
    };
    for id in [SWITCH, AUTO] {
        let mut f = saved(id, "armed", &card(true, "usable", ""));
        let l = look(&mut f, &Data::default());
        assert!(
            l.says(&catalog().w("accounts.title")),
            "the same card on both"
        );
        assert_eq!(
            switches(&l),
            [("switch.1", Ability::Ready), ("switch.2", Ability::Ready)]
        );
    }
    let mut f = saved(SWITCH, "armed", &card(true, "usable", ""));
    view(&Data::default(), &Advanced::default(), |v| {
        laid(&mut f, v);
        let mut meters = vec![];
        v.tree.walk(|n| {
            if n.widget
                .is_some_and(|w| w.said().role == car_ui::access::Role::Progress)
            {
                meters.push(n.rect)
            }
        });
        assert_eq!(meters.len(), 10);
        for (key, last, next) in [("switch.1", 3, 4), ("switch.2", 5, 6)] {
            let at = v.tree.rect(v.nodes.id(key).unwrap());
            assert!(at.y >= meters[last].end_y() && at.end_y() <= meters[next].y);
        }
    });
    let mut f = saved(SWITCH, "armed", &card(false, "usable", ""));
    assert!(switches(&look(&mut f, &Data::default())).is_empty());
    for (store, more) in [
        ("not_file", ""),
        ("usable", r#","switch_state":"switching""#),
    ] {
        let mut f = saved(SWITCH, "armed", &card(true, store, more));
        let l = look(&mut f, &Data::default());
        assert_eq!(
            switches(&l),
            [("switch.1", Ability::Off), ("switch.2", Ability::Off)]
        );
        // The button is off; were it pressed all the same, nothing is asked or sent.
        let out = press(&mut f, "switch.1");
        assert!(
            !out.iter()
                .any(|e| matches!(e, Effect::Ask("advanced.confirm", _)))
        );
        assert!(calls(out).is_empty() && f.question.is_none());
    }
}

/// Read usage stands at the end of the card's title row, only while the feature stands.
#[test]
fn read_usage_stands_beside_the_title_while_it_stands() {
    let title = catalog().w("accounts.title");
    for (state, shown) in [("armed", true), ("shadow", true), ("off", false)] {
        let mut f = saved(AUTO, state, TWO);
        view(&Data::default(), &Advanced::default(), |v| {
            laid(&mut f, v);
            let id = v.nodes.id("accounts.read");
            assert_eq!(id.is_some(), shown, "{state}");
            let mut head = None;
            v.tree.walk(|n| {
                if n.widget.is_some_and(|w| w.name() == title) {
                    head = Some(n.rect)
                }
            });
            if let Some(id) = id {
                let (at, head) = (v.tree.rect(id), head.unwrap());
                assert!(at.x >= head.end_x() && at.y < head.end_y() && at.end_y() > head.y);
            }
        });
    }
}

/// Show a saved account's whole address: with accounts saved, on both cards, and it is account_auto_switch's to keep.
#[test]
fn the_full_address_is_a_choice_wherever_accounts_are_saved() {
    let c = catalog();
    let list = |id: &str| {
        let auto = r#"{"id":"account_auto_switch","state":"armed","stored":"armed","options":[{"key":"full_email","value":2}]}"#;
        let other = r#"{"id":"account_switch","state":"armed","stored":"armed"}"#;
        let rows = if id == AUTO {
            format!("{auto},{other}")
        } else {
            format!("{other},{auto}")
        };
        map(&format!(
            r#"{{"done":true,"generation":8,"capabilities":[{rows}]}}"#
        ))
    };
    for id in [SWITCH, AUTO] {
        for (card, shown) in [(TWO, true), (r#"{"done":true,"store":"usable"}"#, false)] {
            let mut f = saved(id, "armed", card);
            f.c.adopt(list(id));
            assert_eq!(f.c.open, id);
            let mut stood = false;
            view(&Data::default(), &Advanced::default(), |v| {
                laid(&mut f, v);
                stood = v.nodes.id("full.email").is_some();
                assert_eq!(Look::of(v).says(&c.w("option.full_email_note")), shown);
            });
            assert_eq!(stood, shown, "{id}");
            let mut out = vec![];
            f.choose("full.email", None, &mut out);
            let expected = call_of(
                "advanced-option",
                r#"{"capability":"account_auto_switch","key":"full_email","value":1,"generation":8}"#,
            );
            assert_eq!(calls(out), if shown { vec![expected] } else { vec![] });
        }
    }
}

/// The card of the account in use: guidance where the button is not offered, the switch and its results, and the restart.
#[test]
fn the_account_in_use_says_where_it_stands_and_offers_what_can_be_done() {
    let c = catalog();
    let page = |state: &str, card: &str| {
        let mut f = feature(SWITCH, state, &[(NOW, card)]);
        let l = look(&mut f, &Data::default());
        (f, l)
    };
    let title = c.w("account.title");
    let (_, l) = page("off", r#"{"present":true,"button":true}"#);
    assert!(!l.says(&title));
    let (mut f, l) = page("armed", r#"{"present":true,"mask":"a***","plan":"plus"}"#);
    assert!(l.says(&title) && l.says(&c.w("account.guidance")));
    assert!(l.says(&c.fill("account.signed_in", "account", "Plus · a***")));
    assert_eq!(l.button("account.switch"), None);
    assert!(press(&mut f, "account.switch").is_empty());
    let (_, l) = page("shadow", r#"{"present":false}"#);
    assert!(
        l.says(&c.w("account.signed_out")),
        "watched, and signed out"
    );

    let (mut f, l) = page(
        "armed",
        r#"{"present":true,"button":true,"unmeasured":true}"#,
    );
    assert!(l.says(&c.w("account.unmeasured")) && l.says(&c.w("account.button_help")));
    assert_eq!(l.button("account.switch"), Some(Ability::Ready));
    assert_eq!(
        agreed(&mut f, "account.switch", &c.w("confirm.account_switch")),
        call_of("advanced-account-switch", "{}")
    );
    let (mut f, l) = page(
        "armed",
        r#"{"present":true,"button":true,"switch":"waiting"}"#,
    );
    assert!(l.says(&c.w("account.waiting")) && !l.says(&c.w("account.unmeasured")));
    assert_eq!(l.button("account.switch"), Some(Ability::Off));
    assert!(press(&mut f, "account.switch").is_empty());
    for result in ["signed_in", "cancelled", "timed_out", "failed"] {
        let (_, l) = page(
            "armed",
            &format!(r#"{{"present":true,"button":true,"switch":"{result}"}}"#),
        );
        assert!(l.says(&c.w(&format!("account.result.{result}"))));
    }

    let ask = |state: &str, busy: &str| {
        page(
            "armed",
            &format!(r#"{{"present":true,"button":true,"restart":"{state}","busy":[{busy}]}}"#),
        )
    };
    let (mut f, l) = ask("ask", "");
    assert!(l.says(&c.w("account.restart.ask")) && l.says(&c.w("account.restart.help")));
    assert_eq!(l.button("account.switch"), None);
    assert_eq!(l.button("restart.now"), Some(Ability::Ready));
    assert_eq!(
        agreed(&mut f, "restart.now", &c.w("confirm.account_restart")),
        call_of("advanced-account-restart", r#"{"now":true}"#)
    );
    let (mut f, _) = ask("ask", "");
    assert_eq!(
        calls(press(&mut f, "restart.later")),
        [call_of("advanced-account-restart", r#"{"now":false}"#)]
    );
    let (_, l) = ask("ask", r#""turn""#);
    assert!(l.says(&c.w("account.restart.busy")));
    assert_eq!(l.button("restart.now"), Some(Ability::Off));
    let (_, l) = ask("not_now", "");
    assert!(l.says(&c.w("account.restart.needed")) && !l.says(&c.w("account.restart.ask")));
    assert_eq!(l.button("restart.now"), Some(Ability::Ready));
    assert_eq!(l.button("restart.later"), None);
    let (_, l) = ask("restarting", "");
    assert!(
        l.says(&c.w("account.restart.restarting"))
            && l.buttons.iter().all(|b| b.0 != "restart.now")
    );
    for (state, result) in [
        ("restarted", "restarted"),
        ("restarted_signed_out", "signed_out"),
        ("not_running", "not_running"),
        ("not_followed", "not_followed"),
        ("not_ended", "not_ended"),
        ("restart_failed", "failed"),
    ] {
        let (_, l) = ask(state, "");
        assert!(
            l.says(&c.w(&format!("account.restart.result.{result}"))),
            "{state}"
        );
        let again = matches!(state, "not_ended" | "restart_failed");
        assert_eq!(l.button("restart.now").is_some(), again, "{state}");
        assert_eq!(l.button("account.switch").is_some(), !again, "{state}");
    }
}
