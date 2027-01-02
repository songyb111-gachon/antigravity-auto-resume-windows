//! Keep argparse's generated tables intact. Filter before matching abbreviations
//! so a hidden option cannot become the only match or make another ambiguous.
use super::{Action, Parser};
use car_config::names::lacks;

fn offered(name: &str) -> bool {
    match name {
        "compat" | "compat-import" => !lacks("compatibility"),
        // The bridge's own word: the Dashboard reads a product's card with it when its helper is gone.
        "compatibility" => car_config::names::has_compatibility_gate(),
        "compat-refresh" => !lacks("compatibility") || car_config::names::card_refresh(),
        "own-report" => car_config::names::own_report(),
        "home-suggestion" | "home-dismiss" => !lacks("homes"),
        "--codex-exe" | "--codex-home" => !lacks("engine"),
        _ => true,
    }
}

pub(super) fn commands(action: &Action) -> impl Iterator<Item = &'static (&'static str, usize)> {
    action.commands.iter().filter(|(name, _)| offered(name))
}

/// The app executable and data folder occupy the same two parser slots.
/// Keep their destinations so help, --name=value and abbreviations agree.
pub(super) fn flag(action: &Action) -> Option<&'static str> {
    use car_config::names::{APP_EXE, ID};
    use std::sync::LazyLock;
    static EXE: LazyLock<String> = LazyLock::new(|| {
        format!(
            "--{}-exe",
            APP_EXE.trim_end_matches(".exe").to_ascii_lowercase()
        )
    });
    static HOME: LazyLock<String> = LazyLock::new(|| format!("--{ID}-home"));
    if !lacks("engine") {
        return None;
    }
    match action.dest {
        "codex_exe" if !APP_EXE.is_empty() => Some(EXE.as_str()),
        "codex_home" => Some(HOME.as_str()),
        _ => None,
    }
}

pub(super) fn option_strings(parser: &Parser) -> Vec<(&'static str, usize)> {
    let mut found = Vec::new();
    for (index, action) in parser.actions.iter().enumerate() {
        for each in action.strings {
            if let Some(name) = flag(action) {
                found.push((name, index));
            } else if offered(each) {
                found.push((*each, index));
            }
        }
    }
    found
}

fn executable_help() -> String {
    Some(car_config::product_text!(app_exe_help, ""))
        .filter(|key| !key.is_empty())
        .and_then(|key| car_words::l10n::text(key, "en", &[]))
        .unwrap_or_else(|| format!("{} executable", car_config::names::APP))
}

pub(super) fn help(text: &str) -> String {
    use car_config::names::{APP, SLUG, article};
    let text = text.replace(
        &format!("handle a {SLUG}: URI"),
        &format!("handle {} {SLUG}: URI", article::before(SLUG)),
    );
    if car_config::names::LACKS.is_empty() {
        return text;
    }
    let mut out = String::new();
    let flags = crate::parsers_gen::PARSERS[crate::parsers_gen::CLI]
        .actions
        .iter()
        .filter_map(|action| flag(action).map(|name| (action, name)))
        .collect::<Vec<_>>();
    let mut skip = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if skip && trimmed == "threads.\n" {
            continue;
        }
        if !line.starts_with("        ") || trimmed.starts_with('{') || trimmed.starts_with('[') {
            let word = trimmed.split_whitespace().next().unwrap_or_default();
            skip = !offered(word);
            if let Some((action, name)) = flags.iter().find(|(a, _)| a.strings.contains(&word)) {
                let what = if action.dest == "codex_home" {
                    format!("{APP} data folder")
                } else {
                    executable_help()
                };
                out.push_str(&format!("  {name} {}  {what}\n", metavar(name)));
                continue;
            }
        }
        if skip {
            continue;
        }
        let mut line = line.to_owned();
        if let Some((before, tail)) = line.split_once('{')
            && let Some((names, after)) = tail.split_once('}')
        {
            let names = names
                .split(',')
                .filter(|name| offered(name))
                .collect::<Vec<_>>()
                .join(",");
            line = format!("{before}{{{names}}}{after}");
        }
        if lacks("engine") {
            for (action, name) in &flags {
                line = line
                    .replace(action.strings[0], name)
                    .replace(&action.dest.to_uppercase(), &metavar(name));
            }
            if trimmed.starts_with("--live ") {
                line =
                    "  --live         check compatibility now without saving the result\n".into();
                skip = true;
            } else if trimmed.starts_with("--import FILE ") {
                line = "  --import FILE  validate and import local compatibility data\n".into();
                skip = true;
            } else if trimmed.starts_with("compat ") {
                line = format!(
                    "    compat              show compatibility data for {}\n",
                    car_config::names::APP
                );
                skip = true;
            } else if trimmed.starts_with("status ") {
                line = "    status              show enablement, watcher, autostart and record counts\n".into();
                skip = true;
            } else if trimmed.starts_with("doctor ") {
                line = "    doctor              check the local installation (read-only)\n".into();
                skip = true;
            } else if trimmed.starts_with("Local-only Codex ") {
                line = format!(
                    "Local-only usage-limit auto-resume for {}.\n",
                    car_config::names::APP
                );
                skip = true;
            }
        }
        out.push_str(&line);
    }
    out
}

fn metavar(flag: &str) -> String {
    flag.trim_start_matches('-')
        .replace('-', "_")
        .to_ascii_uppercase()
}

#[test]
fn product_report_and_help() {
    use crate::argparse::parse_args;
    use crate::parsers_gen::{BRIDGE, CLI, PARSERS};
    use car_config::names::{APP, SLUG, THIS};
    let row = |key| THIS.entries().find(|(k, _)| *k == key).map(|(_, v)| v);
    let report = (!lacks("engine") && !lacks("compatibility")) || row("own_report") == Some("yes");
    assert_eq!(
        parse_args(PARSERS, BRIDGE, &["own-report".into()]).is_ok(),
        report
    );
    assert_eq!(offered("compat"), !lacks("compatibility"));
    let shown = help(PARSERS[CLI].help);
    let article = if SLUG.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    };
    assert!(
        shown.contains(&format!("handle {article} {SLUG}: URI")),
        "{shown}"
    );
    let expected = row("app_exe_help")
        .and_then(|key| car_words::l10n::text(key, "en", &[]))
        .unwrap_or_else(|| format!("{APP} executable"));
    assert_eq!(executable_help(), expected);
    if lacks("engine") {
        assert!(shown.contains(&expected), "{shown}");
    } else if SLUG == "codex-auto-resume" {
        assert_eq!(shown, PARSERS[CLI].help);
    }
}

#[test]
fn product_contract_flags() {
    use crate::argparse::{Exit, parse_args};
    use crate::parsers_gen::{CLI, PARSERS};
    use car_config::names::{APP_EXE, ID};
    if !lacks("engine") {
        return;
    }
    let exe = format!(
        "--{}-exe",
        APP_EXE.trim_end_matches(".exe").to_ascii_lowercase()
    );
    let home = format!("--{ID}-home");
    let args = parse_args(
        PARSERS,
        CLI,
        &[
            format!("{exe}=meter"),
            home.clone(),
            "here".into(),
            "status".into(),
        ],
    )
    .unwrap_or_else(|_| panic!("{exe} {home}"));
    assert_eq!(args.get("codex_exe").text(), Some("meter"));
    assert_eq!(args.get("codex_home").text(), Some("here"));
    let Err(Exit::Help(help)) = parse_args(PARSERS, CLI, &["--help".into()]) else {
        panic!()
    };
    assert!(help.contains(&exe) && help.contains(&home));
}

#[test]
fn product_contract_compat_help() {
    use crate::argparse::{Exit, parse_args};
    use crate::parsers_gen::{CLI, PARSERS};
    if lacks("compatibility") {
        return;
    }
    let Err(Exit::Help(help)) = parse_args(PARSERS, CLI, &["compat".into(), "--help".into()])
    else {
        panic!("expected compatibility help");
    };
    if lacks("engine") {
        assert!(help.contains("--live") && help.contains("--import FILE"));
        assert!(
            !help.contains("queue --help") && !help.contains("registry document"),
            "{help}"
        );
    } else if car_config::names::LACKS.is_empty() {
        let index = PARSERS[CLI]
            .actions
            .iter()
            .flat_map(|a| a.commands)
            .find(|(name, _)| *name == "compat")
            .unwrap()
            .1;
        assert_eq!(help, PARSERS[index].help);
    }
}

#[test]
fn card_boundary_a_local_card_adds_its_reading_and_its_refresh_to_the_bridge() {
    use crate::argparse::parse_args;
    use crate::parsers_gen::{BRIDGE, CLI, PARSERS};
    let shared = !lacks("compatibility");
    let card = matches!(car_config::product_text!(local_card, ""), "yes");
    let refresh = card && matches!(car_config::product_text!(card_refresh, ""), "yes");
    for (name, expected) in [
        ("compatibility", shared || card),
        ("compat-refresh", shared || refresh),
        ("compat-import", shared),
    ] {
        let taken = parse_args(PARSERS, BRIDGE, &[name.into()]).is_ok();
        assert_eq!(taken, expected, "{name}");
    }
    assert_eq!(parse_args(PARSERS, CLI, &["compat".into()]).is_ok(), shared);
}
