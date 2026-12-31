//! Seat advhost (AUDIT-LEFT W3, row 396): `lan_addresses` asks Windows for the computer's name as
//! `socket.getaddrinfo` hands it over - encoded with the `idna` codec (IDNA 2003: nameprep, then punycode) - never its
//! UTF-16. Each answer below is the reference's Python's own (the bundled 3.14.10, `name.encode("idna")`; None where it
//! raises UnicodeError).

use std::cell::RefCell;

use car_adv_courier::courier::api::lan_addresses_with;
use car_adv_courier::courier::idna::encode;

const ROWS: &[(&str, Option<&str>)] = &[
    // a mark blocked by one of its own class before it: never composed with the letter
    ("g\u{308}\u{301}", Some("xn--g-xbbu")),
    ("z\u{308}\u{301}", Some("xn--z-xbbu")),
    ("a\u{323}\u{301}\u{323}", Some("xn--lsa1e786h")),
    ("ExampleUser", Some("ExampleUser")),
    ("\u{D55C}\u{AD6D}", Some("xn--3e0b707e")),
    ("stra\u{DF}e", Some("strasse")),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
    ),
    (
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        None,
    ),
    (
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.ccc",
        Some("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb.ccc"),
    ),
    ("a..b", None),
    ("a.b.", Some("a.b.")),
    ("", Some("")),
    (".", None),
    ("\u{C4}\u{D6}\u{DC}-PC", Some("xn---pc-pla4gpb")),
    (
        "\u{4F8B}\u{3048}.\u{30C6}\u{30B9}\u{30C8}",
        Some("xn--r8jz45g.xn--zckzah"),
    ),
    ("b\u{FC}cher-PC", Some("xn--bcher-pc-65a")),
    (
        "\u{FF25}\u{FF38}\u{FF21}\u{FF2D}\u{FF30}\u{FF2C}\u{FF25}",
        Some("example"),
    ),
    ("\u{D55C}\u{AD6D}.", Some("xn--3e0b707e.")),
    ("\u{D55C}..\u{AD6D}", None),
    ("xn--abc", Some("xn--abc")),
    ("xn--\u{FC}", None),
    ("\u{645}\u{62B}\u{627}\u{644}", Some("xn--mgbh0fb")),
    ("a\u{645}\u{62B}\u{627}\u{644}", None),
    ("a\u{3000}b", Some("a b")),
    ("e\u{301}x", Some("xn--x-9fa")),
    ("\u{FB01}-\u{E9}", Some("xn--fi--dma")),
    ("\u{AD}\u{200B}", None),
    ("\u{130}stanbul", Some("xn--istanbul-o0e")),
    (
        "\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}\u{DF}",
        None,
    ),
    (
        "\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}\u{D55C}",
        Some("xn--6q8baaaaaaaaaaaaaaaaaaa"),
    ),
    ("a\u{323}\u{302}\u{301}b", Some("xn--b-wbb563s")),
    ("\u{1100}\u{1161}\u{11A8}", Some("xn--p39a")),
    ("\u{1100}\u{AC01}", Some("xn--ypd6740f")),
    ("\u{3A9}\u{345}\u{301}", Some("xn--kxa5c")),
    ("\u{1C5}", Some("xn--d-toa")),
    ("\u{3A3}\u{391}\u{3A3}", Some("xn--mxa9ab")),
    ("\u{1F600}pc", Some("xn--pc-mo82a")),
    ("\u{F73}\u{F71}", Some("xn--kedad")),
    ("\u{C5}\u{30A}", Some("xn--5ca21i")),
    ("\u{2126}x", Some("xn--x-cnb")),
    ("a\u{301}\u{300}\u{327}", Some("xn--1ca00ild")),
];

#[test]
fn each_name_is_encoded_as_the_idna_codec_encodes_it() {
    for (name, wanted) in ROWS {
        assert_eq!(encode(name).as_deref(), *wanted, "{name:?}");
    }
}

#[test]
fn windows_is_asked_for_the_encoded_name() {
    let asked = RefCell::new(Vec::new());
    let lookup = |name: &str| {
        asked.borrow_mut().push(name.to_owned());
        Some(vec![
            [10, 0, 0, 5],
            [127, 0, 0, 1],
            [169, 254, 1, 1],
            [10, 0, 0, 5],
            [192, 168, 1, 2],
        ])
    };
    assert_eq!(
        lan_addresses_with(Some("\u{D55C}\u{AD6D}-PC".to_owned()), &lookup),
        vec!["10.0.0.5", "192.168.1.2"]
    );
    assert_eq!(asked.borrow().as_slice(), ["xn---pc-lt8lk11n"]);
}

#[test]
fn a_name_the_codec_refuses_is_never_looked_up() {
    let asked = RefCell::new(Vec::new());
    let lookup = |name: &str| {
        asked.borrow_mut().push(name.to_owned());
        Some(vec![[10, 0, 0, 5]])
    };
    for name in ["\u{D55C}..\u{AD6D}", &"\u{DF}".repeat(40), &"a".repeat(64)] {
        assert!(
            lan_addresses_with(Some(name.to_owned()), &lookup).is_empty(),
            "{name:?}"
        );
    }
    assert!(lan_addresses_with(None, &lookup).is_empty());
    assert!(asked.borrow().is_empty(), "{:?}", asked.borrow());
}
