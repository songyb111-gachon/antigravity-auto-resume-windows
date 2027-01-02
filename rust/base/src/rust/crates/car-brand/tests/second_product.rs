//! One file of names is a whole product: the made-up one and Antigravity's have every row Codex's table has, in its
//! order, and spell nothing of Codex Auto Resume but what is listed here. tools/second_product.py builds with them.
use car_brand::names::{CODEX, THIS};
use std::collections::BTreeMap;

type Rows = Vec<(&'static str, &'static str)>;

mod example {
    macro_rules! product {
        (@port $port:literal; $($field:ident $constant:ident = $value:literal;)*) => {
            pub const ROWS: &[(&str, &str)] = &[("port", stringify!($port)), $((stringify!($field), $value),)*];
        };
    }
    include!("data/example_names.rs");
}

mod antigravity {
    macro_rules! product {
        (@port $port:literal; $($field:ident $constant:ident = $value:literal;)*) => {
            pub const ROWS: &[(&str, &str)] = &[("port", stringify!($port)), $((stringify!($field), $value),)*];
        };
    }
    include!("data/antigravity_names.rs");
}

/// Files of this repository that are read while it is built: a sister gives its own.
const BUILD: [&str; 5] = [
    "build_manifest",
    "build_icon",
    "words",
    "advanced_build_manifest",
    "advanced_locale",
];
/// What Antigravity's releases have written under Codex's name since their first, kept for their readers' sake.
const HISTORICAL: [&str; 5] = [
    "hook",
    "hook_stem",
    "cache_format",
    "report_format",
    "advanced_format",
];

/// Rows a product may add behind the shared ones. Codex's table has none of them: the code keeps their defaults.
const OPTIONAL: [&str; 30] = [
    "report_rule",
    "report_note",
    "report_windows",
    "log_words",
    "log_home",
    "log_adapter",
    "look",
    "tip_pools",
    "setup_plugin",
    "setup_install_lines",
    "setup_update_lines",
    "setup_remove_lines",
    "setup_held",
    "setup_held_remove",
    "setup_held_word",
    "setup_again_word",
    "setup_without",
    "setup_without_word",
    "setup_no_app",
    "app_exe_help",
    "own_report",
    "local_card",
    "rescan_reason",
    "no_answer_word",
    "updated_from_word",
    "pick_notes",
    "reasons",
    "card_refresh",
    "relay",
    "card_labels",
];

fn codex() -> Rows {
    include_str!("data/codex.tsv")
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect()
}

/// Every spelling of our own name with Codex in it, and the prefixes of our variables and files.
fn spells_codex(value: &str) -> bool {
    let plain: String = value
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    plain.contains("codexautoresume")
        || value.contains("CODEX_AR_")
        || value.contains("codex_compat")
        || value.contains("songyb111-gachon/codex")
}

/// The places a format leaves open, `{version}` and the like, in order.
fn places(value: &str) -> Vec<&str> {
    value
        .split('{')
        .skip(1)
        .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
        .collect()
}

#[test]
fn each_table_is_whole() {
    let codex = codex();
    for rows in [example::ROWS, antigravity::ROWS] {
        let fields = |rows: &[(&'static str, &'static str)]| {
            rows.iter().map(|(field, _)| *field).collect::<Vec<_>>()
        };
        let (shared, added) = rows.split_at(codex.len());
        assert_eq!(fields(shared), fields(&codex));
        let wanted = if rows == antigravity::ROWS {
            &OPTIONAL[..]
        } else {
            &[][..]
        };
        assert_eq!(fields(added), wanted);
        assert!(added.iter().all(|(_, value)| !value.is_empty()));
        for ((field, value), (_, theirs)) in rows.iter().zip(&codex) {
            if *field == "handover_alias" {
                assert_eq!(
                    *value,
                    if rows == antigravity::ROWS {
                        "-Force"
                    } else {
                        ""
                    }
                );
            } else {
                assert!(!value.is_empty() || *field == "lacks", "{field}");
            }
            if *field != "client_type" {
                assert_eq!(places(value), places(theirs), "{field}");
            }
        }
    }
}

#[test]
fn nothing_else_is_spelled_as_codex_auto_resume() {
    for (rows, listed) in [
        (example::ROWS, &[][..]),
        (antigravity::ROWS, &HISTORICAL[..]),
    ] {
        let mut wanted: Vec<_> = if rows == antigravity::ROWS {
            listed.to_vec()
        } else {
            BUILD.to_vec()
        };
        // Three of the build's files carry no name of ours.
        wanted.retain(|field| !field.ends_with("build_manifest") && *field != "words");
        let mut found: Vec<_> = rows
            .iter()
            .filter(|(_, value)| spells_codex(value))
            .map(|(field, _)| *field)
            .collect();
        wanted.sort_unstable();
        found.sort_unstable();
        assert_eq!(found, wanted);
    }
}

#[test]
fn a_product_lacks_only_parts_there_are() {
    use car_brand::names::{LACKS, PARTS, lacks};
    let row = |rows: &[(&str, &'static str)]| rows.iter().find(|(f, _)| *f == "lacks").unwrap().1;
    for words in [LACKS, row(example::ROWS), row(antigravity::ROWS)] {
        assert!(
            words.split_whitespace().all(|one| PARTS.contains(&one)),
            "{words}"
        );
    }
    assert!(
        PARTS
            .iter()
            .all(|part| lacks(part) == LACKS.split_whitespace().any(|one| one == *part))
    );
}

#[test]
fn the_products_do_not_meet() {
    // Two installed products share none of what Windows holds once per user.
    for field in [
        "port",
        "name",
        "slug",
        "windows",
        "scheme_label",
        "protocol_key",
        "aumid",
        "settings_aumid",
        "policy_path",
        "install_root",
        "journal",
        "install_mutex",
        "mutex",
        "stop",
        "wake",
        "close_event",
        "tray_class",
        "window_class",
        "host_class",
        "forms_class",
        "beside_class",
        "home_locks",
        "owner_marker",
        "shortcut",
        "settings",
        "host",
    ] {
        let value = |rows: &[(&'static str, &'static str)]| {
            let rows: BTreeMap<_, _> = rows.iter().copied().collect();
            rows[field].to_ascii_lowercase()
        };
        let all = [
            value(&codex()).trim_matches('"').to_owned(),
            value(example::ROWS),
            value(antigravity::ROWS),
        ];
        assert!(
            all[0] != all[1] && all[1] != all[2] && all[0] != all[2],
            "{field}: {all:?}"
        );
    }
}

#[test]
fn this_build_has_one_table() {
    assert!(std::ptr::eq(CODEX, THIS) || CODEX.entries().eq(THIS.entries()));
    let given: Vec<_> = THIS.entries().collect();
    if !cfg!(car_product_file) {
        assert_eq!(THIS.id, "codex");
        assert_eq!(THIS.slug, "codex-auto-resume");
    } else {
        // The file named to the build is the one that is used, for the literals as well.
        assert_eq!(car_brand::product_text!(slug), THIS.slug);
        assert_ne!(given[0].1, "47615");
    }
}
