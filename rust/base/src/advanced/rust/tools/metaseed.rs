//! The advanced workspace's rustc wrapper for checked builds: the same `-C metadata` from any checkout folder.
//!
//!     metaseed.exe <rustc> <rustc's arguments...>      (cargo runs it as RUSTC_WRAPPER; tools/rustflags.sh sets it)
//!
//! Why (seat reprofix, measured 2026-11-30): cargo hashes a path package into its `-C metadata` by its path relative to
//! the workspace root when it lies under that root, and by its ABSOLUTE path when it does not (cargo's
//! `SourceId::stable_hash`; the stable way out, `profile.trim-paths`, is still nightly-only in cargo 1.100). The
//! advanced workspace (src/advanced/rust, D2) reaches the standard crates by path (`../../rust/crates/...`, outside its
//! root), so their metadata - and the metadata of every crate that depends on them, which cargo mixes in - named the
//! checkout folder. rustc turns `-C metadata` into each crate's StableCrateId, which orders the generic code a crate
//! inlines from another, and so the layout: every advanced program differed by checkout folder. `--remap-path-prefix`
//! reaches paths, not this hash.
//!
//! What it does, for each rustc call cargo makes:
//! * The call compiles a crate whose source lies under CAR_METASEED_ROOT (the repository) but is passed as an absolute
//!   path - cargo passes a source inside the workspace relative to it, so absolute here means "outside the workspace
//!   root" - or the call links a crate this wrapper already rewrote (`--extern` with a `.carmeta` beside it): its
//!   `-C metadata` is replaced by a hash of what identifies the unit without any folder in it - the crate name, every
//!   argument that is not a path cargo chose (out dir, `-L`, extra-filename, the remaps; of a file a build script has
//!   linked in only its name), the source path relative to
//!   the repository, and each `--extern` by name and by the rewritten metadata of that crate (none for a crate cargo
//!   hashed stably: a registry crate, or one inside the workspace root). The new metadata is written beside the outputs
//!   (`<crate><extra>.carmeta` and `lib<crate><extra>.carmeta`) for the crates that link this one.
//! * Every other call (a registry crate, the standard workspace's own crates, `rustc -vV`, `--print`) runs unchanged.
//!   The standard workspace (src/rust/) never reaches outside its root, so rustflags.sh does not even set the wrapper there.
//!
//! The metadata only has to be the same for the same unit and different for different units of one build, which this
//! hash keeps: two units of one crate differ by their features (`--cfg`), crate type, profile flags or dependencies.
//! Std only; built by rustflags.sh with the pinned rustc, tested by crates/car-adv-bin/tests/metaseed.rs.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The suffix of the file beside a rewritten crate's outputs that holds its new metadata.
pub const SIDECAR: &str = "carmeta";

/// Options cargo passes with their value as the next argument that carry no folder (the value is kept in the hash).
const VALUE_OPTIONS: &[&str] = &[
    "-C",
    "--cfg",
    "--check-cfg",
    "--crate-name",
    "--crate-type",
    "--cap-lints",
    "--target",
    "--edition",
    "--emit",
    "--print",
    "-A",
    "-W",
    "-D",
    "-F",
];

/// What a rewritten call runs with, and the metadata written beside its outputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub args: Vec<String>,
    pub metadata: String,
    pub sidecars: Vec<PathBuf>,
}

fn main() {
    std::process::exit(run(std::env::args_os().skip(1).collect()));
}

/// Runs the wrapped rustc; returns the exit code to leave with.
pub fn run(argv: Vec<OsString>) -> i32 {
    let (rustc, args, argfile) = match split(argv) {
        Ok(found) => found,
        Err(message) => {
            eprintln!("metaseed: {message}");
            return 2;
        }
    };
    let root = std::env::var_os("CAR_METASEED_ROOT").map(PathBuf::from);
    let plan = match (&root, strings(&args)) {
        (Some(root), Some(text)) => plan(root, &text, &|path: &Path| {
            std::fs::read_to_string(path).ok()
        }),
        _ => None,
    };
    let mut command = Command::new(&rustc);
    match plan {
        None => {
            match argfile {
                Some(file) => command.arg(format!("@{}", file.display())),
                None => command.args(&args),
            };
        }
        Some(plan) => {
            for sidecar in &plan.sidecars {
                if let Err(error) = std::fs::write(sidecar, &plan.metadata) {
                    eprintln!("metaseed: cannot write {}: {error}", sidecar.display());
                    return 1;
                }
            }
            match argfile {
                Some(file) => {
                    let mut name = file.into_os_string();
                    name.push(".metaseed");
                    let file = PathBuf::from(name);
                    if let Err(error) = std::fs::write(&file, plan.args.join("\n")) {
                        eprintln!("metaseed: cannot write {}: {error}", file.display());
                        return 1;
                    }
                    command.arg(format!("@{}", file.display()))
                }
                None => command.args(&plan.args),
            };
        }
    }
    no_window(&mut command);
    match command.status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!(
                "metaseed: cannot start {}: {error}",
                rustc.to_string_lossy()
            );
            1
        }
    }
}

#[cfg(windows)]
fn no_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    // CREATE_NO_WINDOW: rustc is a console program; its standard handles are still the ones cargo gave this wrapper.
    command.creation_flags(0x0800_0000);
}

#[cfg(not(windows))]
fn no_window(_command: &mut Command) {}

/// The rustc to run, its arguments, and the argument file they came from (cargo passes `@file` when a command line is
/// too long for Windows: the wrapped program on the first line, one argument per line after it).
pub fn split(argv: Vec<OsString>) -> Result<(OsString, Vec<OsString>, Option<PathBuf>), String> {
    let mut argv = argv.into_iter();
    let Some(first) = argv.next() else {
        return Err("no rustc to run".into());
    };
    let rest: Vec<OsString> = argv.collect();
    if rest.is_empty()
        && let Some(file) = first.to_str().and_then(|text| text.strip_prefix('@'))
    {
        let file = PathBuf::from(file);
        let text = std::fs::read_to_string(&file)
            .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        let mut lines = text.lines().map(OsString::from);
        let rustc = lines
            .next()
            .ok_or_else(|| format!("{} is empty", file.display()))?;
        return Ok((rustc, lines.collect(), Some(file)));
    }
    Ok((first, rest, None))
}

fn strings(args: &[OsString]) -> Option<Vec<String>> {
    args.iter()
        .map(|each| each.to_str().map(str::to_owned))
        .collect()
}

/// Lower case with `\` for `/`, for comparing Windows paths.
fn fold(path: &str) -> String {
    path.replace('/', "\\").to_ascii_lowercase()
}

/// `text` with every occurrence of `root` (Windows rules) written `/repo`.
fn scrub(root: &Path, text: &str) -> String {
    let root = fold(&root.to_string_lossy());
    let root = root.trim_end_matches('\\');
    if root.is_empty() {
        return text.to_owned();
    }
    let folded = fold(text);
    let mut out = String::new();
    let mut at = 0;
    while let Some(found) = folded[at..].find(root) {
        out.push_str(&text[at..at + found]);
        out.push_str("/repo");
        at += found + root.len();
    }
    out.push_str(&text[at..]);
    out
}

/// `path` relative to `root` with `/` separators, if it lies under it (Windows rules: case and separator ignored).
pub fn under(root: &Path, path: &str) -> Option<String> {
    let root = fold(&root.to_string_lossy());
    let root = root.trim_end_matches('\\');
    let folded = fold(path);
    let rest = folded.strip_prefix(root)?.strip_prefix('\\')?;
    // The original spelling of the rest (only its case was folded to compare).
    let keep = &path.replace('/', "\\")[path.len() - rest.len()..];
    Some(keep.replace('\\', "/"))
}

/// The rewritten call, or None when this call runs unchanged. `sidecar` reads a `.carmeta` file if it exists.
pub fn plan(
    root: &Path,
    args: &[String],
    sidecar: &dyn Fn(&Path) -> Option<String>,
) -> Option<Plan> {
    let mut kept: Vec<String> = Vec::new();
    let mut externs: Vec<(String, Option<String>)> = Vec::new();
    let mut crate_name = None;
    let mut extra = String::new();
    let mut out_dir = None;
    let mut metadata_at = None;
    let mut outside = false;
    let mut index = 0;
    while index < args.len() {
        let arg = &args[index];
        let next = args.get(index + 1);
        // A value this call gives with the option before it (`-C x`) or after `=` (`--out-dir=x`).
        let (option, value, step) = match arg.split_once('=') {
            Some((option, value)) if option.starts_with("--") => {
                (option, Some(value.to_owned()), 1)
            }
            _ if arg.starts_with('-') && next.is_some() && takes_value(arg) => {
                (arg.as_str(), next.cloned(), 2)
            }
            _ => (arg.as_str(), None, 1),
        };
        match (option, value.as_deref()) {
            ("-C", Some(value)) if value.starts_with("metadata=") => metadata_at = Some(index + 1),
            ("-C", Some(value)) if value.starts_with("extra-filename=") => {
                extra = value["extra-filename=".len()..].to_owned();
            }
            // Incremental builds (never a checked one) name their folder.
            ("-C", Some(value)) if value.starts_with("incremental=") => {}
            ("--out-dir", Some(value)) => out_dir = Some(PathBuf::from(value)),
            ("-L" | "--remap-path-prefix", Some(_)) => {}
            ("--extern", Some(value)) => {
                let (name, path) = value.split_once('=').unwrap_or((value, ""));
                let found = if path.is_empty() {
                    None
                } else {
                    let path = Path::new(path);
                    let stem = path
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    sidecar(&path.with_file_name(format!("{stem}.{SIDECAR}")))
                };
                externs.push((name.to_owned(), found));
            }
            ("--crate-name", Some(value)) => {
                crate_name = Some(value.to_owned());
                kept.push(format!("--crate-name={value}"));
            }
            (_, Some(value)) => {
                kept.push(scrub(root, &format!("{option}={}", linked_file(value))));
            }
            (_, None) if arg.starts_with("-C") && arg.len() > 2 => {
                // `-Cmetadata=x` written as one argument.
                let value = &arg[2..];
                if value.starts_with("metadata=") {
                    metadata_at = Some(index);
                } else if let Some(found) = value.strip_prefix("extra-filename=") {
                    extra = found.to_owned();
                } else if !value.starts_with("incremental=") {
                    kept.push(scrub(root, &format!("-C={}", linked_file(value))));
                }
            }
            (_, None) if arg.starts_with("-L") || arg.starts_with('@') => {}
            (_, None) if !arg.starts_with('-') && arg.ends_with(".rs") => {
                let path = Path::new(arg);
                if path.is_absolute()
                    || arg.starts_with('\\')
                    || arg.as_bytes().get(1) == Some(&b':')
                {
                    match under(root, arg) {
                        Some(relative) => {
                            outside = true;
                            kept.push(format!("source=/repo/{relative}"));
                        }
                        // A registry crate or the toolchain's: cargo hashed it stably.
                        None => kept.push(format!("source={arg}")),
                    }
                } else {
                    kept.push(format!("source={}", arg.replace('\\', "/")));
                }
            }
            (_, None) => kept.push(scrub(root, arg)),
        }
        index += step;
    }
    let linked = externs.iter().any(|(_, found)| found.is_some());
    let (crate_name, metadata_at) = (crate_name?, metadata_at?);
    if !(outside || linked) {
        return None;
    }
    externs.sort();
    let mut hash = Fnv::new();
    hash.write("car-metaseed 2");
    for each in &kept {
        hash.write(each);
    }
    for (name, found) in &externs {
        hash.write(&format!(
            "extern {name}={}",
            found.as_deref().unwrap_or("~")
        ));
    }
    let metadata = hash.hex();
    let mut args = args.to_vec();
    if args[metadata_at].starts_with("-C") {
        args[metadata_at] = format!("-Cmetadata={metadata}");
    } else {
        args[metadata_at] = format!("metadata={metadata}");
    }
    let sidecars = match out_dir {
        Some(dir) => vec![
            dir.join(format!("{crate_name}{extra}.{SIDECAR}")),
            dir.join(format!("lib{crate_name}{extra}.{SIDECAR}")),
        ],
        None => Vec::new(),
    };
    Some(Plan {
        args,
        metadata,
        sidecars,
    })
}

/// `-C link-arg=<file>` by the file's name alone: a build script puts what it made (the version resource, the
/// manifest) in cargo's build folder, which the repeat of a checked build has elsewhere (`--target-dir`), under a unit
/// hash of its own. A switch (`/Brepro`) is kept as it is.
fn linked_file(value: &str) -> String {
    let Some(file) = value.strip_prefix("link-arg=") else {
        return value.to_owned();
    };
    match file.rsplit(['\\', '/']).next() {
        Some(name) if file.as_bytes().get(1) == Some(&b':') || file.starts_with("\\\\") => {
            format!("link-arg={name}")
        }
        _ => value.to_owned(),
    }
}

/// Whether `arg`, given alone, takes the next argument as its value.
fn takes_value(arg: &str) -> bool {
    VALUE_OPTIONS.contains(&arg)
        || matches!(arg, "--out-dir" | "-L" | "--extern" | "--remap-path-prefix")
}

/// FNV-1a, 128 bits: std has no stable hash of its own, and this one needs no key.
pub struct Fnv(u128);

impl Default for Fnv {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv {
    pub fn new() -> Self {
        Fnv(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d)
    }

    /// One field: its length first, so `ab`,`c` and `a`,`bc` differ.
    pub fn write(&mut self, text: &str) {
        for byte in (text.len() as u64)
            .to_le_bytes()
            .iter()
            .chain(text.as_bytes())
        {
            self.0 ^= u128::from(*byte);
            self.0 = self
                .0
                .wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
        }
    }

    pub fn hex(&self) -> String {
        format!("{:016x}", (self.0 >> 64) as u64 ^ self.0 as u64)
    }
}
