//! Keep argparse's generated tables intact. Filter before matching abbreviations
//! so a hidden option cannot become the only match or make another ambiguous.
use super::{Action, Parser};
use car_config::names::lacks;

fn offered(name: &str) -> bool {
    match name {
        "compat" | "compatibility" | "compat-import" | "compat-refresh" => !lacks("compatibility"),
        "own-report" => !lacks("engine") && !lacks("compatibility"),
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

pub(super) fn help(text: &str) -> String {
    if car_config::names::LACKS.is_empty() {
        return text.to_owned();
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
                    "data folder"
                } else {
                    "executable"
                };
                out.push_str(&format!(
                    "  {name} {}  {} {what}\n",
                    metavar(name),
                    car_config::names::APP
                ));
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
