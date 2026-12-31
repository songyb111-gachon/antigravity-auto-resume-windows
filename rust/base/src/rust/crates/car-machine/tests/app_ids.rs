//! Every id form against all four products' own rules (`the port preparation's golden/ids.py`), and what the types refuse beyond them.
use car_machine::app::ids::*;
use car_machine::app::spec::IdentitySpec;
use serde_json::Value;

fn golden() -> Value {
    serde_json::from_str(include_str!("golden/app_ids.json")).expect("golden")
}

fn name(product: ProductId) -> &'static str {
    match product {
        ProductId::Codex => "codex",
        ProductId::Grok => "grok",
        ProductId::Antigravity => "antigravity",
        ProductId::Claude => "claude",
    }
}

/// Every refusal of the types has a normal case beside it here: 1,065 texts, of which many are accepted by each rule.
#[test]
fn every_form_is_the_four_references_form() {
    let golden = golden();
    let cases = golden["ids"].as_array().expect("cases");
    assert!(cases.len() > 900);
    let mut differing = Vec::new();
    let mut accepted = [0usize; 7];
    for case in cases {
        let text = case["text"].as_str().expect("text");
        for product in ProductId::ALL {
            let want = &case[name(product)];
            let ours = [
                (0, "uuid", ConversationId::read(product, text).is_some()),
                (0, "uuid", EventId::read(product, text).is_some()),
                (0, "uuid", TurnId::read(product, text).is_some()),
                (0, "uuid", HistoryId::read(product, text).is_some()),
                (1, "digest", ProjectKey::read(text).is_some()),
                (1, "digest", TaskPrint::read(text).is_some()),
                (2, "marker", Marker::read(product, text).is_some()),
                (3, "client", ClientId::read(product, text).is_some()),
            ];
            for (at, rule, ours) in ours {
                accepted[at] += usize::from(ours);
                if want[rule].as_bool() != Some(ours) {
                    differing.push(format!("{} {rule} {text:?}", name(product)));
                }
            }
        }
        for (at, rule, form) in [
            (4, "request", Form::Hex(32)),
            (5, "claim", Form::Slug { min: 8, max: 64 }),
            (6, "name", Form::Name { min: 1, max: 80 }),
        ] {
            let ours = form.accepts(text);
            accepted[at] += usize::from(ours);
            if case[rule].as_bool() != Some(ours) {
                differing.push(format!("{rule} {text:?}"));
            }
        }
    }
    assert_eq!(differing, Vec::<String>::new());
    assert!(accepted.iter().all(|many| *many >= 20), "{accepted:?}");
}

#[test]
fn marker_prefixes_and_times_are_the_references() {
    let golden = golden();
    for product in ProductId::ALL {
        let prefix = golden["prefixes"][name(product)].as_str().expect("prefix");
        assert_eq!(product.marker_prefix(), prefix);
        assert_eq!(prefix, format!("[{}:", product.slug()));
    }
    let times = golden["times"].as_array().expect("times");
    for case in times {
        let text = case["seconds"].as_str().expect("seconds");
        let value: f64 = text.parse().expect("number");
        let read = Time::new(value);
        assert_eq!(read.is_some(), case["epoch"] == true, "{text}");
        assert!(read.is_none_or(|time| time.seconds().to_bits() == value.to_bits()));
    }
}

const UUID: &str = "0a1b2c3d-0001-4000-8000-000000000001";

#[test]
fn one_text_of_two_products_is_two_names() {
    let [codex, grok, ..] = ProductId::ALL;
    assert_ne!(
        ConversationId::read(codex, UUID),
        ConversationId::read(grok, UUID)
    );
    assert_eq!(
        ConversationId::read(codex, UUID),
        ConversationId::read(codex, UUID)
    );
    assert_ne!(RootId::standard(codex), RootId::standard(grok));
    let marker = "[grok-auto-resume:0123456789abcdef]";
    assert!(Marker::read(grok, marker).is_some());
    for other in [codex, ProductId::Antigravity, ProductId::Claude] {
        assert_eq!(Marker::read(other, marker), None);
    }
}

#[test]
fn a_turn_becomes_the_failed_event_only_by_name() {
    let product = ProductId::Codex;
    let turn = TurnId::read(product, UUID).expect("turn");
    let conversation = ConversationId::read(product, UUID).expect("conversation");
    assert_eq!(EventId::of(&turn), EventId::read(product, UUID).unwrap());
    assert_eq!(
        HistoryId::of(&conversation),
        HistoryId::read(product, UUID).unwrap()
    );
}

const CLAUDE: IdentitySpec = IdentitySpec {
    product: ProductId::Claude,
    roots: &[Form::Name { min: 1, max: 80 }],
    account: Some(Form::Name { min: 1, max: 80 }),
    receipt: Some(Form::Slug { min: 8, max: 64 }),
};

#[test]
fn roots_accounts_and_receipts_follow_the_products_table() {
    assert_eq!(CLAUDE.root(""), Some(RootId::standard(ProductId::Claude)));
    assert_eq!(
        CLAUDE.root("account-2").expect("root").as_str(),
        "account-2"
    );
    assert_eq!(CLAUDE.root("..\\elsewhere"), None);
    assert!(CLAUDE.receipt("claim-0001").is_some());
    assert_eq!(CLAUDE.receipt("Claim-0001"), None);
    let one = CLAUDE.account(&["acc", "org"]).expect("account");
    assert_ne!(Some(&one), CLAUDE.account(&["acc", "other"]).as_ref());
    assert_ne!(Some(&one), CLAUDE.account(&["acc"]).as_ref());
    assert_eq!(CLAUDE.account(&[]), None);
    assert_eq!(CLAUDE.account(&["a", "b", "c"]), None);
    // "/" joins the parts and is in none, so two accounts never have one text.
    assert_eq!(CLAUDE.account(&["acc/org"]), None);
    let none = IdentitySpec {
        account: None,
        receipt: None,
        ..CLAUDE
    };
    assert_eq!(
        (none.account(&["acc"]), none.receipt("claim-0001")),
        (None, None)
    );
}

#[test]
fn an_account_is_never_printed() {
    let account = CLAUDE.account(&["acc", "org"]).expect("account");
    assert_eq!(format!("{account:?}"), "AccountRef(..)");
}

#[test]
fn words_are_words_and_labels_are_one_line() {
    for good in [
        "5h",
        "seven_day_opus",
        "unmeasured:A-M2",
        "3.34.14",
        "USAGE_PRICING_REQUIRED_CHANGEABLE",
        "one_or_more_exposed_windows_exhausted_blocking_bucket_not_attributed",
    ] {
        assert_eq!(
            WindowId::read(good).map(|word| word.to_string()).as_deref(),
            Some(good)
        );
    }
    let long = "a".repeat(WORD_MAX + 1);
    for bad in [
        "",
        "two words",
        "_a",
        "a\n",
        "한글",
        "You've hit your limit",
        &long,
    ] {
        assert_eq!(CategoryId::read(bad), None, "{bad:?}");
    }
    assert!(WindowId::read(&long[1..]).is_some());
    assert_eq!(WindowId::lit("5h"), WindowId::read("5h").unwrap());
    let label = "작업 1: fix (the) thing — 50 %";
    assert_eq!(SafeLabel::read(label).expect("label").as_str(), label);
    assert!(SafeLabel::read(&"한".repeat(256)).is_some());
    for bad in ["", "  ", "two\nlines", "\u{1b}[31m", &"한".repeat(257)] {
        assert!(SafeLabel::read(bad).is_none(), "{bad:?}");
    }
}

/// `overlaps` against every text of the golden file and every pair of forms the products use.
#[test]
fn overlap_is_never_denied_where_a_text_has_both_forms() {
    let forms = [
        Form::Uuid,
        Form::Hex(16),
        Form::Hex(32),
        Form::Hex(64),
        Form::Hex(0),
        Form::Slug { min: 8, max: 64 },
        Form::Slug { min: 1, max: 7 },
        Form::Name { min: 1, max: 80 },
        Form::Name { min: 65, max: 80 },
        Form::Name { min: 9, max: 8 },
    ];
    let golden = golden();
    let cases = golden["ids"].as_array().expect("cases");
    let texts: Vec<&str> = cases.iter().filter_map(|c| c["text"].as_str()).collect();
    for one in forms {
        for two in forms {
            assert_eq!(one.overlaps(two), two.overlaps(one));
            let seen = texts.iter().any(|t| one.accepts(t) && two.accepts(t));
            assert_eq!(one.overlaps(two), seen, "{one:?} {two:?}");
        }
    }
}

#[test]
fn numbers_out_of_range_are_refused() {
    assert_eq!(Sequence::new(-1), None);
    assert_eq!(Sequence::new(0).expect("first step").get(), 0);
    assert_eq!(Sequence::new(i64::MAX).expect("large").get(), i64::MAX);
    let time = Time::new(1_700_000_000.25).expect("time");
    assert_eq!(ProcessStamp::new(0, time), None);
    let stamp = ProcessStamp::new(7, time).expect("process");
    assert_eq!((stamp.pid(), stamp.started_at()), (7, time));
}
