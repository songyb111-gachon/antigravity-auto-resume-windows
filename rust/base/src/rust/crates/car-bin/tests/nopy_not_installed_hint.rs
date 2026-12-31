//! Seat nopy (maintainer, 2026-12-06, "응"): the first-run hint of `setup` on a home with no installation names no Python.
//!
//! The Rust build has no Python, so "Nothing else is needed first: no Python, ..." (v0.6.26's sentence, true then only of
//! the bundled runtime it brought itself) is a leftover of the Python era; docs/rust/PYWORD-AUDIT.md kept it as row A1 and the
//! maintainer asked for it gone, in every language. `setup` on an empty scratch home answers the not-installed message, the
//! bootstrap command and, last, this hint (setup.rs `cmd_setup`); here it is asked in process, in each of the 22 languages,
//! and what it says is held: no word of Python, and the other two clauses (no administrator rights, no manual download)
//! kept, exactly in English and in Korean. The intended difference from v0.6.26 is tests/rustdiff/intended.json's
//! `nopy-not-installed-hint`.

mod twin_machine;

use car_bin::cli::Io;
use twin_machine::{Knobs, Recording, fresh, guards, machine};

/// What `codex-auto-resume setup` prints on a home with nothing installed, in the language `lang` names (the process's
/// override, `CODEX_AUTO_RESUME_LANG`), one line per element, and its exit code.
fn setup_says(place: &std::path::Path, lang: &str) -> (i32, Vec<String>) {
    let home = fresh(place, "empty-home");
    let asked = machine(
        Knobs::new(),
        Recording::new(),
        car_watcher::api::null,
        &[("CODEX_AUTO_RESUME_PLUGIN_HOME", &home.to_string_lossy())],
    );
    // SAFETY: the twin lock is held by the caller, and nothing else of this test binary reads the language meanwhile.
    unsafe { std::env::set_var(car_words::l10n::ENV_LANG, lang) };
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = {
        let mut io = Io {
            out: &mut out,
            err: &mut err,
            silent: false,
        };
        car_bin::roles::dispatch(
            &asked,
            &[],
            &["setup".to_owned()],
            &mut io,
            &mut std::io::empty(),
        )
    };
    unsafe { std::env::remove_var(car_words::l10n::ENV_LANG) };
    let lines = String::from_utf8_lossy(&out)
        .replace("\r\n", "\n")
        .lines()
        .map(str::to_owned)
        .collect();
    (code, lines)
}

#[test]
fn the_not_installed_hint_names_no_python_in_any_language() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("nopy");
    for locale in car_words::l10n::LOCALES {
        let (code, lines) = setup_says(&place, locale);
        assert_eq!(code, 1, "{locale}: not installed ends in an error");
        let hint = lines
            .iter()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or_else(|| panic!("{locale}: setup said nothing"));
        let wanted = car_words::l10n::text("msg.not_installed_hint", locale, &[])
            .unwrap_or_else(|| panic!("{locale}: no hint in the catalog"));
        assert_eq!(
            hint, &wanted,
            "{locale}: the last line is the catalog's hint"
        );
        assert!(
            !hint.to_lowercase().contains("python"),
            "{locale}: the hint names Python: {hint}"
        );
    }
}

#[test]
fn the_english_and_korean_hints_keep_their_other_two_clauses() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("nopy");
    let (_, english) = setup_says(&place, "en");
    assert_eq!(
        english.last().map(String::as_str),
        Some("Nothing else is needed first: no administrator rights and no manual download.")
    );
    let (_, korean) = setup_says(&place, "ko");
    assert_eq!(
        korean.last().map(String::as_str),
        Some("먼저 준비할 것은 없습니다. 관리자 권한도, 수동 다운로드도 필요하지 않습니다.")
    );
}
