//! What tests/test_rtl_values_kept.py held of the C# windows (ledger LED4): a date or a time stays one run inside a
//! right-to-left sentence. The source test reads this window's Rust sources, as the Python one read the C#.
use super::{scan::*, *};
use std::path::Path;

#[test]
fn a_date_and_a_time_are_one_run_in_a_right_to_left_sentence() {
    let mut d = Data::new();
    d.now = 1800000000.;
    d.still_shift = Some(0.);
    let at = 1800000000. + 2. * 3600.;
    for &locale in car_words::l10n::LOCALES {
        let w = Words { locale, data: &d };
        let right = car_ui::layout::Flow::of(locale) == car_ui::layout::Flow::RightToLeft;
        for value in [w.when(at), w.clock_time(at)] {
            assert!(!value.is_empty());
            let kept = format!("\u{202a}{value}\u{202c}");
            let expected = if right { &kept } else { &value };
            assert_eq!(&w.embed(&value), expected, "{locale}");
            let said = w.field("overview.next", "time", &value);
            assert!(said.contains(expected.as_str()), "{locale}: {said}");
            assert_eq!(said.contains('\u{202a}'), right, "{locale}: {said}");
        }
    }
}

#[test]
fn no_date_goes_bare_into_a_window_cell_or_sentence() {
    let (read, bare) = scan(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    assert!(bare.is_empty(), "{bare:#?}");
    assert!(read > 15, "the window's dates were not read: {read}");
}

#[test]
fn the_scan_sees_a_bare_date() {
    let sample = concat!(
        "fn cell(w: &Words<'_>) -> Vec<String> {\n",
        "    vec![w.when(at)]\n",
        "}\n",
        "fn sentence(w: &Words<'_>) -> String {\n",
        "    let time = w.clock_time(at);\n",
        "    w.s(\"k\").replace(\"{time}\", &time)\n",
        "}\n",
        "fn kept(w: &Words<'_>) -> String {\n",
        "    let time = w.clock_time(at);\n",
        "    w.field(\"k\", \"time\", &time) + &w.embed(w.when(at))\n",
        "}\n",
    );
    let found = bare_dates(sample);
    let lines: Vec<_> = found.iter().map(|l| l.split(':').next().unwrap()).collect();
    assert_eq!(lines, ["2", "6"], "{found:?}");
}
