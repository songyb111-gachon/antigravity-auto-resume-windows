//! Seat acctmask (issue #74): saved accounts whose v0.6.26 masks read the same are told apart by the fewest extra
//! letters (`accounts::masks`), deterministic and independent of the list's order; a list with no collision shows
//! exactly what v0.6.26 shows.
//!
//! Run: `cargo test --locked -p car-adv --test acctmask` (in src/advanced/rust).

use car_adv_store::state::seam::accounts::{mask, masks};
use car_machine::json::{Str, Value};

fn text(value: &str) -> Value {
    Value::Str(Str::new(value))
}

fn points(points: &[u32]) -> Value {
    Value::Str(Str::from_code_points(points.iter().copied()).unwrap())
}

fn shown(emails: &[Value]) -> Vec<Option<String>> {
    masks(emails)
        .into_iter()
        .map(|each| {
            each.map(|each| {
                each.code_points()
                    .map(|point| char::from_u32(point).unwrap_or('?'))
                    .collect()
            })
        })
        .collect()
}

fn all(emails: &[&str]) -> Vec<String> {
    let values: Vec<Value> = emails.iter().map(|each| text(each)).collect();
    shown(&values).into_iter().map(Option::unwrap).collect()
}

#[test]
fn a_list_with_no_collision_shows_what_v0626_shows() {
    let emails = [
        "umeyir@gmail.com",
        "zed@example.org",
        "x@localhost",
        " Person@Example.COM ",
    ];
    let values: Vec<Value> = emails.iter().map(|each| text(each)).collect();
    let single: Vec<Option<Str>> = values.iter().map(mask).collect();
    assert_eq!(masks(&values), single);
    assert_eq!(all(&emails[..2]), ["u•••@g•••.com", "z•••@e•••.org"]);
}

#[test]
fn two_accounts_with_one_first_letter_show_a_second() {
    assert_eq!(
        all(&["umeyir@gmail.com", "ugur@gmail.com"]),
        ["um•••@g•••.com", "ug•••@g•••.com"]
    );
}

#[test]
fn three_accounts_take_the_letters_all_three_need() {
    assert_eq!(
        all(&["umeyir@gmail.com", "umut@gmail.com", "ugur@gmail.com"]),
        ["ume•••@g•••.com", "umu•••@g•••.com", "ugu•••@g•••.com"]
    );
}

#[test]
fn a_long_common_start_gives_way_to_the_last_letter() {
    assert_eq!(
        all(&["john.smith1@x.com", "john.smith2@x.com"]),
        ["j•••1@x•••.com", "j•••2@x•••.com"]
    );
    // A difference in the middle alone: the start grows until it reaches it.
    assert_eq!(
        all(&["abxcd@x.com", "abycd@x.com"]),
        ["abx•••@x•••.com", "aby•••@x•••.com"]
    );
}

#[test]
fn identical_local_parts_widen_the_domain_only() {
    assert_eq!(
        all(&["user@gmail.com", "user@gmx.com"]),
        ["u•••@gma•••.com", "u•••@gmx•••.com"]
    );
    assert_eq!(
        all(&["user@mail.a.com", "user@mail.b.com"]),
        ["u•••@mail.a.com", "u•••@mail.b.com"]
    );
    // Only the pair that shares its part before @ widens; the third keeps its domain as v0.6.26 shows it.
    assert_eq!(
        all(&["user@gmail.com", "user@gmx.com", "ulla@gmail.com"]),
        ["us•••@gma•••.com", "us•••@gmx•••.com", "ul•••@g•••.com"]
    );
}

#[test]
fn a_one_letter_local_part() {
    assert_eq!(
        all(&["a@gmail.com", "ab@gmail.com"]),
        ["a•••@g•••.com", "ab•••@g•••.com"]
    );
    assert_eq!(
        all(&["a@gmail.com", "a@gmx.com"]),
        ["a•••@gma•••.com", "a•••@gmx•••.com"]
    );
}

#[test]
fn non_ascii_letters_and_surrogates_count_as_python_counts_them() {
    // Dotted and dotless i are different letters: different first letters are no collision at all.
    assert_eq!(
        all(&["ıpek@gmail.com", "ipek@gmail.com"]),
        ["ı•••@g•••.com", "i•••@g•••.com"]
    );
    assert_eq!(
        all(&["aıla@x.com", "aila@x.com"]),
        ["aı•••@x•••.com", "ai•••@x•••.com"]
    );
    assert_eq!(
        all(&["İsmail@x.com", "İsa@x.com"]),
        ["İ•••l@x•••.com", "İ•••a@x•••.com"]
    );
    // A pair outside the BMP is one code point; half a pair is one too, kept as Python keeps it.
    assert_eq!(
        all(&["\u{1F600}a@x.com", "\u{1F600}b@x.com"]),
        ["\u{1F600}a•••@x•••.com", "\u{1F600}b•••@x•••.com"]
    );
    let lone = [
        points(&[0x61, 0xD800, 0x62, 0x40, 0x78, 0x2E, 0x63, 0x6F, 0x6D]),
        points(&[0x61, 0xD800, 0x63, 0x40, 0x78, 0x2E, 0x63, 0x6F, 0x6D]),
    ];
    let found: Vec<Vec<u32>> = masks(&lone)
        .into_iter()
        .map(|each| each.unwrap().code_points().collect())
        .collect();
    let bullets = [0x2022, 0x2022, 0x2022];
    let tail = [0x40, 0x78, 0x2022, 0x2022, 0x2022, 0x2E, 0x63, 0x6F, 0x6D];
    assert_eq!(found[0], [&[0x61][..], &bullets, &[0x62], &tail].concat());
    assert_eq!(found[1], [&[0x61][..], &bullets, &[0x63], &tail].concat());
}

#[test]
fn the_same_address_twice_and_what_is_not_an_address() {
    let values = [
        text("u@g.com"),
        text(" u@g.com "),
        Value::Null,
        Value::from(5),
        text("no-at"),
        text("u@g.com"),
    ];
    assert_eq!(
        shown(&values),
        [
            Some("u•••@g•••.com".into()),
            Some("u•••@g•••.com".into()),
            None,
            None,
            None,
            Some("u•••@g•••.com".into())
        ]
    );
}

/// A small generator of addresses that collide often (no crate: a fixed linear congruential sequence).
fn corpus(seed: u64, count: usize) -> Vec<String> {
    let mut state = seed;
    let mut next = |bound: u64| {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) % bound
    };
    let letters = ['a', 'b', 'ı', 'i', '\u{1F600}'];
    let domains = [
        "g.com",
        "gm.com",
        "gma.com",
        "x.org",
        "mail.a.com",
        "mail.b.com",
        "localhost",
    ];
    (0..count)
        .map(|_| {
            let length = 1 + next(5) as usize;
            let local: String = (0..length)
                .map(|_| letters[next(letters.len() as u64) as usize])
                .collect();
            format!("{local}@{}", domains[next(domains.len() as u64) as usize])
        })
        .collect()
}

#[test]
fn every_different_address_reads_differently_whatever_the_order() {
    for seed in 0..200u64 {
        let emails = corpus(seed, 2 + (seed % 7) as usize);
        let values: Vec<Value> = emails.iter().map(|each| text(each)).collect();
        let found = shown(&values);
        for (one, first) in emails.iter().enumerate() {
            for (other, second) in emails.iter().enumerate() {
                assert_eq!(
                    first == second,
                    found[one] == found[other],
                    "{emails:?} -> {found:?}"
                );
            }
            // Never fewer letters than v0.6.26's mask: the person's first letter and the domain's stay where they were.
            let base: String = mask(&values[one])
                .unwrap()
                .code_points()
                .map(|point| char::from_u32(point).unwrap())
                .collect();
            let mine = found[one].as_ref().unwrap();
            assert_eq!(base.chars().next(), mine.chars().next());
            if let Some((_, last)) = base.rsplit_once('.') {
                assert!(mine.ends_with(&format!(".{last}")), "{base} -> {mine}");
            }
        }
        let mut reversed = values.clone();
        reversed.reverse();
        let mut back = shown(&reversed);
        back.reverse();
        assert_eq!(found, back, "{emails:?}");
        let mut rotated = values.clone();
        rotated.rotate_left(1);
        let mut again = shown(&rotated);
        again.rotate_right(1);
        assert_eq!(found, again, "{emails:?}");
    }
}
