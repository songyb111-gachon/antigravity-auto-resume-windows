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

pub(super) fn option_strings(parser: &Parser) -> Vec<(&'static str, usize)> {
    let mut found = Vec::new();
    for (index, action) in parser.actions.iter().enumerate() {
        for each in action.strings {
            if offered(each) {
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
    let mut skip = false;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if skip && trimmed == "threads.\n" {
            continue;
        }
        if !line.starts_with("        ") || trimmed.starts_with('{') || trimmed.starts_with('[') {
            skip = !offered(trimmed.split_whitespace().next().unwrap_or_default());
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
            line = line
                .replace(" [--codex-exe CODEX_EXE]", "")
                .replace("[--codex-home CODEX_HOME] ", "");
            if trimmed.starts_with("status ") {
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
