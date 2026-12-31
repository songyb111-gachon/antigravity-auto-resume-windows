//! The source scan of tests/test_rtl_values_kept.py (ledger LED4) over a window's Rust sources.
use std::path::{Path, PathBuf};

/// A date or a time as the windows write one, and the helper that hands one on.
const DATED: [&str; 4] = [".when(", ".clock_time(", "time(self,", "time(c,"];
/// What keeps its value one run: the two embeds, and a sentence's token.
const KEPT: [&str; 3] = ["embed", "field", "fill"];
/// Written to be compared or to name a file, never shown.
const OWN: [&str; 3] = [
    "w.when(at)\n        .split_whitespace()",
    "let stamp = w.when(now).replace(",
    "w.when(d.now).chars().take(10)",
];

/// The names of the calls still open at `end` of `text`, innermost last.
fn open_calls(text: &str) -> Vec<&str> {
    let mut open = vec![];
    for (i, c) in text.char_indices() {
        match c {
            '(' => {
                let from = text[..i]
                    .rfind(|c: char| !c.is_alphanumeric() && c != '_')
                    .map_or(0, |j| j + text[j..].chars().next().unwrap().len_utf8());
                open.push(&text[from..i]);
            }
            ')' => {
                open.pop();
            }
            _ => {}
        }
    }
    open
}
/// Each line that puts a date into a cell or a sentence bare: neither kept where it is written, nor held by a name
/// that is only used where it is kept.
pub(crate) fn bare_dates(source: &str) -> Vec<String> {
    // Comments are not code.
    let text: String = source
        .lines()
        .map(|l| l.split("//").next().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\n");
    let line = |at: usize| {
        let n = text[..at].matches('\n').count();
        format!("{}: {}", n + 1, source.lines().nth(n).unwrap().trim())
    };
    let function = |at: usize| text[..at].rfind("fn ").unwrap_or(0);
    let kept = |at: usize| {
        open_calls(&text[function(at)..at])
            .iter()
            .any(|name| KEPT.contains(name))
    };
    let mut found = vec![];
    for dated in DATED {
        for (at, _) in text.match_indices(dated) {
            if text[..at].ends_with("fn ")
                || OWN.iter().any(|own| {
                    text.match_indices(own)
                        .any(|(i, _)| i <= at && at < i + own.len())
                })
                || kept(at)
            {
                continue;
            }
            // The name the value is held by: the nearest `let` whose statement is still open here.
            let held = text[function(at)..at]
                .rfind("let ")
                .map(|i| &text[function(at) + i + 4..at])
                .filter(|rest| !rest.contains(';'))
                .map(|rest| {
                    rest.split(|c: char| !c.is_alphanumeric() && c != '_')
                        .next()
                        .unwrap_or_default()
                });
            let Some(name) = held else {
                // The tail of the helper `time`, whose callers are read as dates themselves.
                if !text[function(at)..].starts_with("fn time(") {
                    found.push(line(at));
                }
                continue;
            };
            // Joined to a sentence bare: put into a token by hand, or added to a string.
            let after = &text[at..];
            let body = &after[..after.find("\nfn ").unwrap_or(after.len())];
            for bare in [
                format!("\", {name})"),
                format!("\", &{name})"),
                format!("+ &{name}"),
                format!("push_str(&{name})"),
            ] {
                for (i, _) in body.match_indices(&bare) {
                    if !kept(at + i) {
                        found.push(line(at + i));
                    }
                }
            }
        }
    }
    found
}
fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name != "work_tests" {
                sources(&path, found)
            }
        }
        // Test code is left out: a test compares what was written.
        else if name.ends_with(".rs")
            && !name.contains("test")
            && !name.ends_with("gaps.rs")
            && name != "audit.rs"
        {
            found.push(path)
        }
    }
}

/// How many dates the sources under `folder` write, and each line that puts one in bare.
pub(crate) fn scan(folder: &Path) -> (usize, Vec<String>) {
    let mut files = vec![];
    sources(folder, &mut files);
    let mut read = 0;
    let mut bare = vec![];
    for path in files {
        let source = std::fs::read_to_string(&path).unwrap().replace('\r', "");
        read += DATED
            .iter()
            .map(|d| source.matches(d).count())
            .sum::<usize>();
        bare.extend(
            bare_dates(&source)
                .into_iter()
                .map(|line| format!("{}:{line}", path.display())),
        );
    }
    (read, bare)
}
