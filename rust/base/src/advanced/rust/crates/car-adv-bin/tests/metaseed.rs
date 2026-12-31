//! tools/metaseed.rs, the rustc wrapper of the advanced workspace's checked builds (seat reprofix): the same unit gets
//! the same `-C metadata` from any checkout folder, different units get different ones, and everything cargo hashes
//! stably already runs unchanged. The end-to-end proof is tools/check_rebuild.sh with CAR_REBUILD_ADVANCED_ELSEWHERE=1.

#[allow(dead_code)]
#[path = "../../../tools/metaseed.rs"]
mod metaseed;

use metaseed::{Fnv, Plan, plan, split, under};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The rustc call cargo makes for a standard crate reached from the advanced workspace in the checkout at `root`,
/// with the folder-dependent values cargo chose there (`metadata`, `extra`).
fn standard_call(root: &str, metadata: &str, extra: &str) -> Vec<String> {
    let ws = format!("{root}\\advanced\\rust");
    let out = format!("{ws}\\target\\release\\build\\car-platform\\{extra}\\out");
    [
        "--crate-name",
        "car_platform",
        "--edition=2024",
        &format!("{root}\\rust\\crates\\car-platform\\src\\lib.rs"),
        "--error-format=json",
        "--crate-type",
        "lib",
        "--emit=dep-info,metadata,link",
        "-C",
        "opt-level=3",
        "--cfg",
        "feature=\"default\"",
        "-C",
        &format!("metadata={metadata}"),
        "-C",
        &format!("extra-filename=-{extra}"),
        "--out-dir",
        &out,
        "-L",
        &format!("dependency={ws}\\target\\release\\deps"),
        "--extern",
        &format!("windows_sys={ws}\\target\\release\\deps\\libwindows_sys-{extra}.rmeta"),
        &format!("--remap-path-prefix={ws}=/build"),
        &format!("--remap-path-prefix={root}=/repo"),
        "-C",
        "link-arg=/Brepro",
    ]
    .iter()
    .map(|each| each.to_string())
    .collect()
}

fn none(_: &Path) -> Option<String> {
    None
}

fn planned(root: &str, args: &[String]) -> Plan {
    plan(Path::new(root), args, &none).expect("a crate outside the workspace root is rewritten")
}

#[test]
fn a_standard_crate_gets_the_same_metadata_from_two_checkout_folders() {
    let first = planned(
        "D:\\one\\repo",
        &standard_call("D:\\one\\repo", "0385f5e901568766", "aaaa"),
    );
    let second = planned(
        "C:\\elsewhere\\x\\repo",
        &standard_call("C:\\elsewhere\\x\\repo", "efcb7b3e0f556667", "bbbb"),
    );
    assert_eq!(first.metadata, second.metadata);
    assert_eq!(first.metadata.len(), 16);
    let at = first
        .args
        .iter()
        .position(|each| each.starts_with("metadata="))
        .unwrap();
    assert_eq!(first.args[at], format!("metadata={}", first.metadata));
    // Nothing else in the call is touched: cargo's paths stay as they were.
    let mut cargo = standard_call("D:\\one\\repo", "0385f5e901568766", "aaaa");
    cargo[at] = first.args[at].clone();
    assert_eq!(first.args, cargo);
    assert_eq!(
        first.sidecars,
        [
            PathBuf::from(
                "D:\\one\\repo\\advanced\\rust\\target\\release\\build\\car-platform\\aaaa\\out\\car_platform-aaaa.carmeta"
            ),
            PathBuf::from(
                "D:\\one\\repo\\advanced\\rust\\target\\release\\build\\car-platform\\aaaa\\out\\libcar_platform-aaaa.carmeta"
            ),
        ]
    );
}

/// The release's second build has a target folder of its own beside the first's: a program whose build script links a
/// resource in was told apart by that folder, and so laid out otherwise (the release's dry run of 2026-12-26).
#[test]
fn a_resource_a_build_script_links_in_is_known_by_its_name() {
    let root = "D:\\one\\repo";
    let call = |target: &str, unit: &str, name: &str| {
        let mut call = standard_call(root, "0385f5e901568766", "aaaa");
        let file = format!("{root}\\{target}\\release\\build\\car-adv-bin/{unit}\\out\\{name}");
        call.extend(["-C".into(), format!("link-arg={file}")]);
        planned(root, &call)
    };
    let first = call("advanced\\rust\\target", "2d94", "hook-version.res");
    let again = call(
        "build/repeat/advanced/rust/target",
        "2d94",
        "hook-version.res",
    );
    let unit = call("advanced\\rust\\target", "77aa", "hook-version.res");
    let other = call("advanced\\rust\\target", "2d94", "setup-version.res");
    assert_eq!(first.metadata, again.metadata);
    assert_eq!(first.metadata, unit.metadata);
    assert_ne!(first.metadata, other.metadata);
    assert!(
        first
            .args
            .last()
            .unwrap()
            .ends_with("2d94\\out\\hook-version.res")
    );
    let mut switch = standard_call(root, "0385f5e901568766", "aaaa");
    switch.extend(["-C".into(), "link-arg=/DEBUG:NONE".into()]);
    let plain = planned(root, &standard_call(root, "0385f5e901568766", "aaaa"));
    assert_ne!(planned(root, &switch).metadata, plain.metadata);
}

#[test]
fn a_different_unit_gets_a_different_metadata() {
    let root = "D:\\one\\repo";
    let base = planned(root, &standard_call(root, "1", "aaaa")).metadata;
    let changed = |from: &str, to: &str| {
        let args: Vec<String> = standard_call(root, "1", "aaaa")
            .into_iter()
            .map(|each| if each == from { to.to_owned() } else { each })
            .collect();
        assert_ne!(
            args,
            standard_call(root, "1", "aaaa"),
            "{from} is in the call"
        );
        planned(root, &args).metadata
    };
    for (from, to) in [
        ("feature=\"default\"", "feature=\"other\""),
        ("lib", "rlib"),
        ("car_platform", "car_platforms"),
        ("opt-level=3", "opt-level=2"),
        ("--edition=2024", "--edition=2021"),
        (
            "D:\\one\\repo\\rust\\crates\\car-platform\\src\\lib.rs",
            "D:\\one\\repo\\rust\\crates\\car-platform\\src\\main.rs",
        ),
    ] {
        assert_ne!(changed(from, to), base, "{from} -> {to}");
    }
}

#[test]
fn a_crate_inside_the_workspace_root_that_links_no_rewritten_crate_runs_unchanged() {
    let root = "D:\\one\\repo";
    let mut args = standard_call(root, "1", "aaaa");
    args[3] = "crates\\car-adv\\src\\lib.rs".into();
    assert_eq!(plan(Path::new(root), &args, &none), None);
    // A registry crate: an absolute source outside the repository.
    args[3] = "C:\\home\\.cargo\\registry\\src\\index.crates.io-1\\serde-1.0.0\\src\\lib.rs".into();
    assert_eq!(plan(Path::new(root), &args, &none), None);
    // The calls cargo makes to learn about rustc.
    for call in [
        vec!["-vV"],
        vec!["-", "--crate-name", "___", "--print=file-names"],
    ] {
        let call: Vec<String> = call.into_iter().map(str::to_owned).collect();
        assert_eq!(plan(Path::new(root), &call, &none), None);
    }
}

#[test]
fn a_crate_that_links_a_rewritten_one_is_rewritten_by_what_that_one_became() {
    let root = "D:\\one\\repo";
    let mut args = standard_call(root, "1", "aaaa");
    args[1] = "car_adv".into();
    args[3] = "crates\\car-adv\\src\\lib.rs".into();
    let seen = |value: &'static str| {
        move |path: &Path| {
            assert_eq!(
                path,
                Path::new(
                    "D:\\one\\repo\\advanced\\rust\\target\\release\\deps\\libwindows_sys-aaaa.carmeta"
                )
            );
            Some(value.to_owned())
        }
    };
    let first = plan(Path::new(root), &args, &seen("0123456789abcdef")).expect("rewritten");
    let again = plan(Path::new(root), &args, &seen("0123456789abcdef")).unwrap();
    let other = plan(Path::new(root), &args, &seen("fedcba9876543210")).unwrap();
    assert_eq!(first.metadata, again.metadata);
    assert_ne!(first.metadata, other.metadata);
}

#[test]
fn the_one_argument_metadata_form_and_windows_spelling_are_understood() {
    let root = "D:\\One\\Repo";
    let mut args = standard_call("d:/one/repo", "1", "aaaa");
    let at = args.iter().position(|each| each == "metadata=1").unwrap();
    args.remove(at - 1);
    args[at - 1] = "-Cmetadata=1".into();
    let made = planned(root, &args);
    assert_eq!(made.args[at - 1], format!("-Cmetadata={}", made.metadata));
    assert_eq!(
        under(
            Path::new("D:\\One\\Repo\\"),
            "d:/one/repo/rust/crates/X/src/lib.rs"
        )
        .as_deref(),
        Some("rust/crates/X/src/lib.rs")
    );
    assert_eq!(
        under(Path::new("D:\\One\\Repo"), "D:\\One\\Repository\\lib.rs"),
        None
    );
}

#[test]
fn an_argument_file_is_read_with_the_program_on_its_first_line() {
    let folder = std::env::temp_dir().join(format!("car-metaseed-test-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("args");
    std::fs::write(&file, "C:\\toolchain\\rustc.exe\n--crate-name\nx\n").unwrap();
    let (rustc, args, from) = split(vec![OsString::from(format!("@{}", file.display()))]).unwrap();
    assert_eq!(rustc, OsString::from("C:\\toolchain\\rustc.exe"));
    assert_eq!(args, [OsString::from("--crate-name"), OsString::from("x")]);
    assert_eq!(from, Some(file.clone()));
    let (rustc, args, from) = split(vec!["rustc".into(), "-vV".into()]).unwrap();
    assert_eq!(
        (rustc, args, from),
        (OsString::from("rustc"), vec![OsString::from("-vV")], None)
    );
    assert!(split(Vec::new()).is_err());
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn the_hash_keeps_field_boundaries() {
    let hex = |fields: &[&str]| {
        let mut hash = Fnv::new();
        for each in fields {
            hash.write(each);
        }
        hash.hex()
    };
    assert_ne!(hex(&["ab", "c"]), hex(&["a", "bc"]));
    assert_eq!(hex(&["ab", "c"]), hex(&["ab", "c"]));
}
