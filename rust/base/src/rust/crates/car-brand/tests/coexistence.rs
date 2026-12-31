//! Port fixtures distinguish proposed defaults from the conflicting registrations seen in old releases.
// This comparison always needs all four products, including the original registration.
macro_rules! product {
    (@port $port:literal; $($field:ident $constant:ident = $value:literal;)*) => {
        fn published() -> Names {
            [("port", stringify!($port)), $((stringify!($field), $value),)*]
                .into_iter().map(|(k, v)| (k, v.to_owned())).collect()
        }
    };
}
include!("../src/codex.rs");
use std::collections::{BTreeMap, BTreeSet};

type Names = BTreeMap<&'static str, String>;

fn fixture(data: &'static str) -> Names {
    let mut names = Names::new();
    for row in data.lines() {
        let mut fields = row.split('\t');
        let key = fields.next().unwrap();
        let text = fields.next().unwrap();
        let reference = fields.next().unwrap();
        assert!(fields.next().is_none());
        let (source, number) = reference.rsplit_once(':').unwrap();
        assert!(source.starts_with("D:/") && number.parse::<u32>().unwrap() > 0);
        // The only escapes in these source spellings are path separators and the owner's newline.
        let name = text.strip_prefix('"').unwrap().strip_suffix('"').unwrap();
        let name = name.replace("\\\\", "\\").replace("\\n", "\n");
        assert!(!name.is_empty());
        assert!(names.insert(key, name).is_none(), "{key}");
    }
    names
}

fn products() -> [Names; 4] {
    let mut codex: Names = if car_brand::names::IS_CODEX {
        car_brand::names::CODEX
            .entries()
            .map(|(k, v)| (k, v.to_owned()))
            .collect()
    } else {
        published()
    };
    for (alias, key) in [
        ("scheme", "slug"),
        ("mcp", "slug"),
        ("plugin", "slug"),
        ("uninstall", "windows"),
        ("home_locks", "slug"),
    ] {
        codex.insert(alias, codex[key].clone());
    }
    codex.insert(
        "close_event",
        codex["close_event"].trim_end_matches("{}").to_owned(),
    );
    for (key, kind) in [
        ("card_class", "Card"),
        ("menu_class", "Menu"),
        ("popup_class", "Popup"),
        ("tip_class", "Tip"),
    ] {
        codex.insert(key, codex["window_class"].replace("{class_type}", kind));
    }
    [
        codex,
        fixture(include_str!("data/antigravity.tsv")),
        fixture(include_str!("data/grok.tsv")),
        fixture(include_str!("data/claude.tsv")),
    ]
}

fn collisions(products: &[Names]) -> BTreeSet<String> {
    let mut owners: BTreeMap<(&str, String), BTreeSet<&str>> = BTreeMap::new();
    for p in products {
        let mut claim = |space, name: &str| {
            let folded = name
                .replace('/', "\\")
                .trim_end_matches([' ', '.'])
                .to_lowercase()
                .replace("%d", "{}");
            owners
                .entry((space, folded))
                .or_default()
                .insert(p["name"].as_str());
        };
        for key in [
            "install_root",
            "journal",
            "owner_marker",
            "shortcut",
            "windows",
            "uninstall",
            "policy_path",
            "scheme",
            "port",
            "marker",
            "client_namespace",
            "marketplace",
            "plugin",
            "mcp",
            "mcp_uri",
            "dpapi",
            "home_locks",
        ] {
            claim(key, &p[key]);
        }
        for key in [
            "env_home",
            "env_exe",
            "env_keep_entry",
            "env_plugin_home",
            "env_lang",
            "env_arg",
            "env_relaunched",
            "env_after_stop",
        ] {
            let actual = if key == "env_exe" && p.contains_key("env_codex_exe") {
                "env_codex_exe"
            } else {
                key
            };
            claim("environment", &p[actual]);
        }
        let protocol_key = p["protocol_key"].replace("%s", &p["scheme"]);
        claim("registry", &protocol_key);
        claim("registry", &p["aumid_key"].replace("%s", &p["aumid"]));
        if let Some(suffix) = p.get("command_suffix") {
            claim("registry", &format!("{protocol_key}{suffix}"));
        } else {
            claim("registry", &p["command_key"]);
        }
        // Named Windows synchronization objects occupy one namespace, even across object kinds.
        for key in [
            "install_mutex",
            "mutex",
            "stop",
            "wake",
            "demo",
            "close_event",
        ] {
            claim("kernel", &p[key]);
        }
        for key in ["aumid", "settings_aumid"] {
            claim("aumid", &p[key]);
        }
        for key in [
            "card_class",
            "menu_class",
            "popup_class",
            "tip_class",
            "tray_class",
        ] {
            claim("class", &p[key]);
        }
        for key in ["host_class", "forms_class", "beside_class", "access_class"] {
            if let Some(class) = p.get(key) {
                claim("class", class);
            }
        }
        // The same settings.json is safe under distinct roots. Check the composed path.
        claim(
            "state",
            &format!("{}/{}", p["install_root"], p["state_dir"]),
        );
        claim(
            "policy",
            &format!("{}/{}", p["policy_path"], p["policy_flag"]),
        );
    }
    owners
        .into_iter()
        .filter(|(_, who)| who.len() > 1)
        .map(|((key, _), who)| {
            format!(
                "{}: {}",
                key,
                who.into_iter().collect::<Vec<_>>().join(", ")
            )
        })
        .collect()
}

#[test]
fn registrations_and_default_ports_are_disjoint() {
    let list = products();
    assert_eq!(collisions(&list), BTreeSet::new());
    for p in &list {
        assert_eq!(p["marker"], format!("[{}:", p["slug"]));
        assert_eq!(p["owner_marker"], format!(".owned-by-{}", p["slug"]));
        assert_eq!(p["scheme"], p["slug"]);
        assert_eq!(p["chat_link"], format!("{}:chat?thread=", p["scheme"]));
        // This inherited destination is not a registration. It needs an app-specific review.
        assert_eq!(p["chat_prefix"], "codex://threads/");
        assert_eq!(p.keys().filter(|key| key.starts_with("tool_")).count(), 20);
    }
}

#[test]
fn case_aliases_and_cross_kind_collisions_are_detected() {
    let mut list = products();
    let baseline = collisions(&list);
    for (first, next) in [
        ("install_root", "install_root"),
        ("windows", "windows"),
        ("wake", "mutex"),
        ("settings_aumid", "aumid"),
        ("marker", "marker"),
        ("tray_class", "popup_class"),
        ("scheme", "scheme"),
        ("port", "port"),
        ("plugin", "plugin"),
        ("marketplace", "marketplace"),
        ("mcp", "mcp"),
        ("mcp_uri", "mcp_uri"),
        ("client_namespace", "client_namespace"),
    ] {
        let alias = list[0][first].to_uppercase();
        let previous = list[1].insert(next, alias).unwrap();
        assert_ne!(collisions(&list), baseline, "{first} vs {next}");
        list[1].insert(next, previous);
    }
    assert_eq!(collisions(&list), baseline);
}

#[test]
fn original_registrations_reproduce_the_reviewed_collisions() {
    let mut list = products();
    for product in &mut list {
        for key in [
            "port",
            "plugin",
            "marketplace",
            "mcp",
            "mcp_uri",
            "client_namespace",
        ] {
            if let Some(value) = product.get(format!("observed_{key}").as_str()).cloned() {
                product.insert(key, value);
            }
        }
    }
    let mut expected = BTreeSet::from([
        "port: Claude Auto Resume, Codex Auto Resume, Grok Auto Resume".to_owned(),
    ]);
    for key in [
        "client_namespace",
        "marketplace",
        "plugin",
        "mcp",
        "mcp_uri",
    ] {
        expected.insert(format!("{key}: Codex Auto Resume, Grok Auto Resume"));
    }
    assert_eq!(collisions(&list), expected);
}
