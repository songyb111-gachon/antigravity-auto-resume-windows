use car_machine::app::{
    error::{
        Answer::{self, Known},
        Found,
    },
    evidence::*,
    ids::*,
    model::{Choice, Look, Return, Selected, Target, When},
    spec::IdentitySpec,
};
const UUID: &str = "12345678-1234-4234-8234-123456789abc";
fn at(n: f64) -> Time {
    Time::new(n).unwrap()
}
fn fixture(product: ProductId) -> (Choice, Usage, Vec<WindowId>) {
    let ids = IdentitySpec {
        product,
        roots: &[],
        account: Some(Form::Hex(2)),
        receipt: None,
    };
    let account = ids.account(&["aa"]).unwrap();
    let windows = vec![WindowId::lit("5h"), WindowId::lit("weekly")];
    let scope = Scope {
        root: RootId::standard(product),
        surface: SurfaceId::lit("test"),
    };
    let choice = Choice {
        conversation: Conversation::new(scope, ConversationId::read(product, UUID).unwrap())
            .unwrap(),
        stop: Anchor {
            event: EventId::read(product, UUID).unwrap(),
            index: Sequence::new(1).unwrap(),
        },
        original: "gemini-x".into(),
        from: PoolId::lit("gemini"),
        account: account.clone(),
        after: Return::NextRecovery,
        when: When::Limit,
        target: Target::Named {
            id: "claude-b".into(),
            pool: PoolId::lit("claude_gpt"),
            minimum: 10,
        },
    };
    let usage = Usage {
        quota: QuotaKey {
            owner: Known(account),
            pool: PoolId::lit("claude_gpt"),
        },
        live: Known(Live {
            read_at: at(900.),
            blocked: Known(None),
            windows: windows
                .iter()
                .map(|id| Window {
                    length: car_machine::app::error::Answer::Unknown(
                        car_machine::app::error::Reason::NOT_LOOKED_AT,
                    ),
                    used_percent: car_machine::app::error::Answer::Unknown(
                        car_machine::app::error::Reason::NOT_LOOKED_AT,
                    ),
                    id: Known(id.clone()),
                    remaining: Known(Remaining::Share(0.1)),
                    reset: Answer::of(None, "none"),
                })
                .collect(),
        }),
        paid: Known(PaidUse::Excluded),
        last_stop: Found::whole(vec![]),
    };
    (choice, usage, windows)
}
fn look<'a>(choice: &'a Choice, usage: &'a Usage, windows: &'a [WindowId]) -> Look<'a> {
    Look {
        choice,
        usage,
        windows,
        current: Known(&choice.original),
        now: at(1000.),
        stopped_at: at(899.),
        armed: Known(true),
        matches_stop: Known(true),
        supported: Known(true),
        listed_at: Known(at(450.)),
    }
}

#[test]
fn recheck_the_same_choice_after_the_claim() {
    let (c, u, w) = fixture(ProductId::Antigravity);
    let select = || Selected::new(&look(&c, &u, &w)).unwrap();
    assert!(select().requires(&["5h", "weekly"]));
    assert!(!select().requires(&["5h"]));
    let mut last = look(&c, &u, &w);
    assert!(select().recheck(&last));
    last.armed = Known(false);
    assert!(!select().recheck(&last));
    last.armed = Known(true);
    last.now = at(999.);
    assert!(!select().recheck(&last));
    last.now = at(1051.);
    assert!(!select().recheck(&last));
    last.listed_at = Known(at(1000.));
    assert!(select().recheck(&last));
    last.now = at(1201.);
    assert!(!select().recheck(&last));
    let mut new = c.clone();
    new.stop.index = Sequence::new(2).unwrap();
    assert!(!select().recheck(&look(&new, &u, &w)));
    new = c.clone();
    new.after = Return::Stay;
    assert!(!select().recheck(&look(&new, &u, &w)));
    new.when = When::DueReturn;
    assert!(Selected::new(&look(&new, &u, &w)).is_none());
    new.after = Return::NextRecovery;
    assert!(Selected::new(&look(&new, &u, &w)).is_some());
    let mut changed = look(&new, &u, &w);
    changed.current = Known("gemini-edited");
    assert!(Selected::new(&changed).is_none());
}

#[test]
fn no_credit_or_owner_inference() {
    let (c, u, w) = fixture(ProductId::Antigravity);
    let ok = |usage: &Usage| Selected::new(&look(&c, usage, &w)).is_some();
    assert!(ok(&u));
    let mut bad = u.clone();
    bad.paid = Known(PaidUse::Possible);
    assert!(!ok(&bad));
    bad.paid = Answer::of(None, "no_setting");
    assert!(!ok(&bad));
    bad = u.clone();
    bad.quota.owner = Answer::of(None, "unknown");
    assert!(!ok(&bad));
    bad = u.clone();
    bad.quota.pool = c.from.clone();
    assert!(!ok(&bad));
    bad = u.clone();
    bad.last_stop = Found::partial(vec![], "missing");
    assert!(!ok(&bad));
    bad.last_stop = Found::whole(vec![LastStop {
        stopped_at: Known(at(880.)),
        reset: Known(Reset::At(at(1050.))),
    }]);
    assert!(!ok(&bad));
    bad.last_stop.items[0].reset = Known(Reset::At(at(899.)));
    assert!(ok(&bad));
    bad = u.clone();
    for left in [
        Remaining::Share(0.09),
        Remaining::Share(1.1),
        Remaining::Amount(5.),
    ] {
        let Known(live) = &mut bad.live else { panic!() };
        live.windows[1].remaining = Known(left);
        assert!(!ok(&bad));
    }
    bad = u.clone();
    let Known(live) = &mut bad.live else { panic!() };
    live.windows[1].id = live.windows[0].id.clone();
    assert!(!ok(&bad));
    let mut l = look(&c, &u, &w);
    l.stopped_at = at(901.);
    assert!(Selected::new(&l).is_none());
}

#[test]
fn codex_default_needs_capacity_and_restoration() {
    let (mut c, mut u, w) = fixture(ProductId::Codex);
    c.original = "original".into();
    c.target = Target::Default;
    c.after = Return::RestoreSettings;
    u.quota.pool = c.from.clone();
    assert!(Selected::new(&look(&c, &u, &w)).is_none());
    c.when = When::Capacity;
    let mut last = look(&c, &u, &w);
    last.listed_at = Answer::of(None, "native_default");
    assert!(Selected::new(&last).unwrap().recheck(&last));
    c.after = Return::Stay;
    assert!(Selected::new(&look(&c, &u, &w)).is_none());
}
