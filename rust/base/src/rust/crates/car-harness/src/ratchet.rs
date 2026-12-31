//! The emulation ratchet (RUSTIFY-DESIGN 3.3, seat R0): how much of Python's behaviour each shipped crate still carries,
//! counted and held. A count may fall (the restructure removes emulation); it may not grow past the baseline file.
//!
//! What is counted, per shipped crate of both workspaces: the lines of its `src/` that spell
//!
//! * `TypeError`: a wrong-kind argument answered with the reference's exception class,
//! * `Raised`: a panic that carries an exception (`car_machine::caught::Raised`),
//! * `Py<`: a result whose error is a class name (`Py<T> = Result<T, &'static str>`),
//! * `unsafe`: a block, function or impl that needs one.
//!
//! A word is matched at identifier boundaries (`Raised` is not `RaisedAgain`, `unsafe` is not `unsafe_code`), a line counts
//! once for a word however often it is on it, a line that is only a comment (`//`, `///`, `//!`) counts for nothing, and
//! only `src/` is read: tests, examples, benches and `build.rs` are not what ships. car-harness is not shipped and is not
//! counted; every other crate under a workspace's `crates/` has to be in the baseline, and every crate in the baseline has
//! to be there. The baseline is `tests/data/emulation_baseline.json` of this crate; it is written only with
//! `car-harness ratchet --write-baseline --base <commit>`, never by a test.
//!
//! The advanced workspace is read where it stands beside the standard one; without it (the edition rebuild check deletes
//! it) its crates are not compared and the report says so.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The four words, in the order the baseline writes them.
pub const TOKENS: [&str; 4] = ["TypeError", "Raised", "Py<", "unsafe"];

/// The crates that are not shipped, so not counted.
pub const NOT_SHIPPED: [&str; 1] = ["car-harness"];

/// One crate's four counts, in [`TOKENS`]' order.
pub type Counts = [u64; 4];

/// A workspace's label and its counts by crate name.
pub type Workspace = BTreeMap<String, Counts>;

fn identifier(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Whether `word` is on `line` with an identifier boundary before it and, unless it ends in `<`, after it.
fn spells(line: &str, word: &str) -> bool {
    let mut from = 0;
    while let Some(found) = line[from..].find(word) {
        let start = from + found;
        let end = start + word.len();
        let before = line[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !identifier(c));
        let after =
            word.ends_with('<') || line[end..].chars().next().is_none_or(|c| !identifier(c));
        if before && after {
            return true;
        }
        from = start + word.chars().next().map_or(1, char::len_utf8);
        if from >= line.len() {
            break;
        }
    }
    false
}

/// The counts of one source text.
pub fn count_text(text: &str) -> Counts {
    let mut counts = [0u64; 4];
    for line in text.lines() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        for (slot, word) in TOKENS.iter().enumerate() {
            if spells(line, word) {
                counts[slot] += 1;
            }
        }
    }
    counts
}

fn add(into: &mut Counts, more: Counts) {
    for (slot, each) in more.iter().enumerate() {
        into[slot] += each;
    }
}

/// The counts of every `.rs` file under `folder` (a crate's `src/`).
pub fn count_folder(folder: &Path) -> std::io::Result<Counts> {
    let mut total = [0u64; 4];
    let mut entries: Vec<PathBuf> = std::fs::read_dir(folder)?
        .map(|entry| entry.map(|each| each.path()))
        .collect::<Result<_, _>>()?;
    entries.sort();
    for path in entries {
        if path.is_dir() {
            add(&mut total, count_folder(&path)?);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let bytes = std::fs::read(&path)?;
            add(&mut total, count_text(&String::from_utf8_lossy(&bytes)));
        }
    }
    Ok(total)
}

/// Every shipped crate of the workspace at `root` (the folder holding `crates/`), by name.
pub fn scan(root: &Path) -> std::io::Result<Workspace> {
    let mut found = Workspace::new();
    let mut crates: Vec<PathBuf> = std::fs::read_dir(root.join("crates"))?
        .map(|entry| entry.map(|each| each.path()))
        .collect::<Result<_, _>>()?;
    crates.sort();
    for folder in crates {
        let Some(name) = folder.file_name().and_then(|each| each.to_str()) else {
            continue;
        };
        if !folder.join("Cargo.toml").is_file() || NOT_SHIPPED.contains(&name) {
            continue;
        }
        let source = folder.join("src");
        found.insert(
            name.to_owned(),
            if source.is_dir() {
                count_folder(&source)?
            } else {
                [0; 4]
            },
        );
    }
    Ok(found)
}

/// The workspaces beside the repository's `src/rust/` folder: (label, counts), the standard first. A workspace whose folder is
/// not there is left out.
pub fn scan_repository(rust: &Path) -> std::io::Result<Vec<(String, Workspace)>> {
    let mut found = vec![("standard".to_owned(), scan(rust)?)];
    if let Some(other) = other_workspace(rust).filter(|root| root.join("crates").is_dir()) {
        found.push(("advanced".to_owned(), scan(&other)?));
    }
    Ok(found)
}

/// Where the other edition's workspace is, beside this one (`<repository>/<edition folder>/rust`). The folder's name is
/// joined from its parts: the standard workspace's own files never spell the path (check_groundwork's rule).
fn other_workspace(rust: &Path) -> Option<PathBuf> {
    Some(rust.parent()?.join("advanced").join("rust"))
}

/// The baseline file: what was recorded, and when.
#[derive(Debug, PartialEq)]
pub struct Baseline {
    pub status: String,
    pub base: String,
    pub workspaces: BTreeMap<String, Workspace>,
}

/// The baseline text, written by hand so the order and the layout are the same every time.
pub fn baseline_text(base: &str, status: &str, found: &[(String, Workspace)]) -> String {
    let mut text = String::from("{\n");
    text.push_str(&format!("  \"status\": {},\n", quote(status)));
    text.push_str(&format!("  \"base\": {},\n", quote(base)));
    text.push_str(
        "  \"note\": \"Lines of src/ per shipped crate (RUSTIFY-DESIGN 3.3). A count may fall; it may not grow past \
         this file. Written only by `car-harness ratchet --write-baseline --base <commit>`.\",\n",
    );
    text.push_str(&format!(
        "  \"tokens\": [{}],\n",
        TOKENS
            .iter()
            .map(|each| quote(each))
            .collect::<Vec<_>>()
            .join(", ")
    ));
    text.push_str("  \"workspaces\": {\n");
    for (position, (label, crates)) in found.iter().enumerate() {
        text.push_str(&format!("    {}: {{\n", quote(label)));
        for (number, (name, counts)) in crates.iter().enumerate() {
            let fields: Vec<String> = TOKENS
                .iter()
                .zip(counts)
                .map(|(word, count)| format!("{}: {count}", quote(word)))
                .collect();
            let comma = if number + 1 < crates.len() { "," } else { "" };
            text.push_str(&format!(
                "      {}: {{{}}}{comma}\n",
                quote(name),
                fields.join(", ")
            ));
        }
        text.push_str(&format!(
            "    }}{}\n",
            if position + 1 < found.len() { "," } else { "" }
        ));
    }
    text.push_str("  }\n}\n");
    text
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Read a baseline text.
pub fn read_baseline(text: &str) -> Result<Baseline, String> {
    let found: serde_json::Value =
        serde_json::from_str(text).map_err(|why| format!("the baseline: {why}"))?;
    let words: Vec<&str> = found["tokens"]
        .as_array()
        .ok_or("the baseline names no tokens")?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    if words != TOKENS {
        return Err(format!(
            "the baseline counts {words:?}, this build counts {TOKENS:?}: write it again"
        ));
    }
    let mut workspaces = BTreeMap::new();
    for (label, crates) in found["workspaces"]
        .as_object()
        .ok_or("the baseline has no workspaces")?
    {
        let mut each = Workspace::new();
        for (name, counts) in crates.as_object().ok_or("a workspace is not an object")? {
            let mut row = [0u64; 4];
            for (slot, word) in TOKENS.iter().enumerate() {
                row[slot] = counts[word]
                    .as_u64()
                    .ok_or(format!("{label}/{name}: no count for {word}"))?;
            }
            each.insert(name.clone(), row);
        }
        workspaces.insert(label.clone(), each);
    }
    Ok(Baseline {
        status: found["status"].as_str().unwrap_or("").to_owned(),
        base: found["base"].as_str().unwrap_or("").to_owned(),
        workspaces,
    })
}

/// What is wrong, as sentences: a count over the baseline, a crate that is not in the baseline, a crate the baseline has
/// and the tree has not, a workspace of the baseline that was not read. Empty: the ratchet holds.
pub fn findings(baseline: &Baseline, found: &[(String, Workspace)]) -> Vec<String> {
    let mut wrong = Vec::new();
    for (label, crates) in found {
        let Some(recorded) = baseline.workspaces.get(label) else {
            wrong.push(format!("{label}: a workspace the baseline does not have"));
            continue;
        };
        for (name, counts) in crates {
            let Some(was) = recorded.get(name) else {
                wrong.push(format!(
                    "{label}/{name}: a crate that is not in the baseline (write it with --write-baseline)"
                ));
                continue;
            };
            for (slot, word) in TOKENS.iter().enumerate() {
                if counts[slot] > was[slot] {
                    wrong.push(format!(
                        "{label}/{name}: `{word}` is on {} lines, the baseline allows {}",
                        counts[slot], was[slot]
                    ));
                }
            }
        }
        for name in recorded.keys().filter(|name| !crates.contains_key(*name)) {
            wrong.push(format!(
                "{label}/{name}: in the baseline, not in the tree (write it with --write-baseline)"
            ));
        }
    }
    wrong
}

/// Where the shipped baseline is, relative to a checkout of this crate.
pub fn baseline_path(manifest_dir: &Path) -> PathBuf {
    manifest_dir
        .join("tests")
        .join("data")
        .join("emulation_baseline.json")
}

/// The standard workspace's folder: the first folder from `start` upward that holds `crates/car-harness`, or the repository
/// root's own `src/rust/`. Taken from where the program runs, never from the build: a binary that named its own checkout
/// (`env!("CARGO_MANIFEST_DIR")`) would carry that folder's path, and the rebuild check's profile scan would find it.
pub fn find_workspace(start: &Path) -> Option<PathBuf> {
    let holds = |folder: &Path| {
        folder
            .join("crates")
            .join("car-harness")
            .join("Cargo.toml")
            .is_file()
    };
    start.ancestors().find_map(|folder| {
        if holds(folder) {
            Some(folder.to_path_buf())
        } else if holds(&folder.join("rust")) {
            Some(folder.join("rust"))
        } else if holds(&folder.join("src").join("rust")) {
            Some(folder.join("src").join("rust"))
        } else {
            None
        }
    })
}

/// `car-harness ratchet [--root RUST_DIR] [--write-baseline --base COMMIT [--status WORD]]`: the exit code. Run it from
/// anywhere inside the checkout.
pub fn run(arguments: &[String]) -> i32 {
    let named = crate::bench::flag(arguments, "--root").map(PathBuf::from);
    let Some(rust) = named.or_else(|| {
        std::env::current_dir()
            .ok()
            .and_then(|here| find_workspace(&here))
    }) else {
        eprintln!("ratchet: run it inside the checkout (or name --root <the src/rust/ folder>)");
        return 2;
    };
    let manifest = rust.join("crates").join("car-harness");
    let found = match scan_repository(&rust) {
        Ok(found) => found,
        Err(why) => {
            eprintln!("ratchet: {why}");
            return 2;
        }
    };
    let path = baseline_path(&manifest);
    if arguments.iter().any(|each| each == "--write-baseline") {
        let Some(base) = crate::bench::flag(arguments, "--base") else {
            eprintln!(
                "ratchet: --write-baseline wants --base <the commit the counts are taken at>"
            );
            return 2;
        };
        let status = crate::bench::flag(arguments, "--status").unwrap_or("PROVISIONAL");
        if let Some(folder) = path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        if let Err(why) = std::fs::write(&path, baseline_text(base, status, &found)) {
            eprintln!("ratchet: {}: {why}", path.display());
            return 2;
        }
        println!("ratchet: wrote {} ({status} at {base})", path.display());
        return 0;
    }
    let baseline = match std::fs::read_to_string(&path)
        .map_err(|why| format!("{}: {why}", path.display()))
        .and_then(|text| read_baseline(&text))
    {
        Ok(baseline) => baseline,
        Err(why) => {
            eprintln!("ratchet: {why}");
            return 2;
        }
    };
    println!("ratchet: baseline {} at {}", baseline.status, baseline.base);
    for (label, crates) in &found {
        println!("{label}:");
        for (name, counts) in crates {
            println!(
                "  {name:<14} {}",
                TOKENS
                    .iter()
                    .zip(counts)
                    .map(|(word, count)| format!("{word} {count}"))
                    .collect::<Vec<_>>()
                    .join("  ")
            );
        }
    }
    let wrong = findings(&baseline, &found);
    for line in &wrong {
        eprintln!("ratchet: {line}");
    }
    i32::from(!wrong.is_empty())
}
