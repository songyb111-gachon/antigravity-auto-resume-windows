//! The emulation ratchet (RUSTIFY-DESIGN 3.3, seat R0): the shipped crates of both workspaces carry no more of Python's
//! behaviour than the baseline file allows, and the ratchet itself is held by tests that break it on purpose.
//!
//! The first two tests read the real tree and the shipped baseline. The rest build small scratch workspaces under the temp
//! folder and prove each way the ratchet can fail: a count raised, a crate that is not in the list, a crate that is in the
//! list and gone, a workspace the baseline does not know, a baseline of other words. Nothing here writes the baseline: it is
//! written only by `car-harness ratchet --write-baseline --base <commit>`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use car_harness::ratchet::{
    TOKENS, Workspace, baseline_path, baseline_text, count_text, find_workspace, findings,
    read_baseline, scan, scan_repository,
};

fn rust_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the workspace above crates/car-harness")
        .to_path_buf()
}

/// A scratch workspace: `crates/<name>/Cargo.toml` and `crates/<name>/<path>` for each file given.
struct Tree(PathBuf);

impl Tree {
    fn new(files: &[(&str, &str, &str)]) -> Tree {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "car-ratchet-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&root);
        let tree = Tree(root);
        for (name, path, text) in files {
            tree.put(name, path, text);
        }
        tree
    }

    fn put(&self, name: &str, path: &str, text: &str) {
        let folder = self.0.join("crates").join(name);
        std::fs::create_dir_all(&folder).expect("crate folder");
        std::fs::write(folder.join("Cargo.toml"), "[package]\n").expect("manifest");
        let file = folder.join(path);
        std::fs::create_dir_all(file.parent().expect("a parent")).expect("source folder");
        std::fs::write(file, text).expect("source");
    }

    fn found(&self) -> Vec<(String, Workspace)> {
        vec![("standard".to_owned(), scan(&self.0).expect("scan"))]
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn baseline_of(found: &[(String, Workspace)]) -> car_harness::ratchet::Baseline {
    read_baseline(&baseline_text("abc123", "PROVISIONAL", found)).expect("a baseline reads back")
}

// ---------------------------------------------------------------------------------------------- the real tree

/// Keep the original library ceiling across extractions, even after the individual
/// crate baselines have been redistributed. The two programs have separate budgets.
#[test]
fn splitting_the_library_does_not_grow_the_total() {
    let found = scan_repository(&rust_root()).expect("scan the shipped sources");
    let Some((_, crates)) = found.iter().find(|(edition, _)| edition == "advanced") else {
        return; // Standard-only checkout.
    };
    let mut total = [0_u64; 4];
    for (name, counts) in crates {
        if name.ends_with("-bin") || name.ends_with("-host") {
            continue;
        }
        println!("{name}: {counts:?}");
        for (sum, value) in total.iter_mut().zip(counts) {
            *sum += value;
        }
    }
    for ((word, count), limit) in TOKENS.into_iter().zip(total).zip([81, 879, 64, 1]) {
        assert!(count <= limit, "{word}: {count} exceeds {limit}");
    }
}

#[test]
fn the_counts_do_not_grow_past_the_baseline() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(baseline_path(manifest))
        .expect("tests/data/emulation_baseline.json");
    let baseline = read_baseline(&text).expect("the baseline reads");
    let found = scan_repository(&rust_root()).expect("both workspaces are read");
    let wrong = findings(&baseline, &found);
    assert!(
        wrong.is_empty(),
        "the ratchet is broken:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn the_baseline_holds_every_shipped_crate_of_the_standard_workspace() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(baseline_path(manifest)).expect("the baseline file");
    let baseline = read_baseline(&text).expect("the baseline reads");
    // PROVISIONAL until the main session resets it at the alpha's commit (`--write-baseline --base <sha> --status ALPHA`).
    assert!(
        !baseline.status.is_empty() && !baseline.base.is_empty(),
        "{baseline:?}"
    );
    let standard = baseline
        .workspaces
        .get("standard")
        .expect("the standard workspace");
    assert_eq!(
        standard.len(),
        20,
        "{:?}",
        standard.keys().collect::<Vec<_>>()
    );
    assert!(
        !standard.contains_key("car-harness"),
        "car-harness is not shipped"
    );
    for name in [
        "car-machine",
        "car-engine",
        "car-platform",
        "car-host",
        "car-legacy",
        "car-ui",
        "car-window",
        "car-tray",
    ] {
        assert!(standard.contains_key(name), "{name}");
    }
    // The emulation is there to be counted: car-machine carries the exceptions' names and the Windows crate the unsafe.
    assert!(
        standard["car-machine"][..3].iter().all(|count| *count > 0),
        "{:?}",
        standard["car-machine"]
    );
    assert!(
        standard["car-platform"][3] > 0,
        "{:?}",
        standard["car-platform"]
    );
}

#[test]
fn running_the_ratchet_without_the_flag_never_writes_the_baseline() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = baseline_path(manifest);
    let before = std::fs::read(&path).expect("the baseline");
    let modified = std::fs::metadata(&path)
        .and_then(|each| each.modified())
        .ok();
    assert_eq!(
        car_harness::ratchet::run(&[]),
        0,
        "the tree is inside its baseline"
    );
    // The flag without the commit it records is refused, and writes nothing either.
    assert_eq!(
        car_harness::ratchet::run(&["--write-baseline".to_owned()]),
        2
    );
    assert_eq!(std::fs::read(&path).expect("the baseline"), before);
    assert_eq!(
        std::fs::metadata(&path)
            .and_then(|each| each.modified())
            .ok(),
        modified
    );
}

// ---------------------------------------------------------------------------------------------- the counting

#[test]
fn a_word_counts_at_identifier_boundaries_once_per_line() {
    let text = "\
fn a() -> Py<u8> { Err(\"TypeError\") }
fn b() { panic_any(Raised { class: \"TypeError\" }); Raised }
unsafe fn c() {}
#![forbid(unsafe_code)]
struct RaisedAgain; struct NotPy<T>(T); let TypeErrors = 1; let my_unsafe = 2;
// unsafe Py< Raised TypeError in a comment
/// unsafe Py< Raised TypeError in a doc comment
let x = 1; // unsafe after code counts: it is on a code line
";
    // lines: a: Py< + TypeError; b: Raised + TypeError; c: unsafe; the trailing comment line: unsafe
    assert_eq!(
        count_text(text),
        [2, 1, 1, 2],
        "TypeError, Raised, Py<, unsafe"
    );
}

#[test]
fn only_src_counts_and_car_harness_does_not() {
    let tree = Tree::new(&[
        ("car-a", "src/lib.rs", "unsafe fn f() {}\n"),
        ("car-a", "src/deep/more.rs", "fn g() -> Py<u8> { Ok(1) }\n"),
        (
            "car-a",
            "tests/t.rs",
            "unsafe fn t() {}\nPy<\nTypeError\nRaised\n",
        ),
        ("car-a", "examples/e.rs", "unsafe fn e() {}\n"),
        ("car-a", "build.rs", "unsafe fn b() {}\n"),
        ("car-harness", "src/lib.rs", "unsafe fn h() {}\n"),
    ]);
    let found = tree.found();
    assert_eq!(
        found[0].1.keys().collect::<Vec<_>>(),
        ["car-a"],
        "car-harness is not shipped"
    );
    assert_eq!(found[0].1["car-a"], [0, 0, 1, 1]);
}

// ---------------------------------------------------------------------------------------------- the ways it fails

#[test]
fn a_raised_count_raised_in_a_scratch_copy_fails_the_ratchet() {
    let tree = Tree::new(&[
        ("car-a", "src/lib.rs", "fn f() -> Py<u8> { Ok(1) }\n"),
        ("car-b", "src/lib.rs", "fn g() {}\n"),
    ]);
    let baseline = baseline_of(&tree.found());
    assert!(
        findings(&baseline, &tree.found()).is_empty(),
        "equal counts hold"
    );
    // One more line of each word in car-a.
    for (word, line) in [
        ("TypeError", "fn t() { let _ = \"TypeError\"; }\n"),
        ("Raised", "fn r() { panic_any(Raised); }\n"),
        ("Py<", "fn p() -> Py<u8> { Ok(2) }\n"),
        ("unsafe", "unsafe fn u() {}\n"),
    ] {
        let mutated = Tree::new(&[
            ("car-a", "src/lib.rs", "fn f() -> Py<u8> { Ok(1) }\n"),
            ("car-b", "src/lib.rs", "fn g() {}\n"),
        ]);
        mutated.put("car-a", "src/more.rs", line);
        let wrong = findings(&baseline, &mutated.found());
        assert!(
            wrong
                .iter()
                .any(|each| each.contains("car-a") && each.contains(word)),
            "{word}: {wrong:?}"
        );
        assert!(
            wrong.iter().all(|each| !each.contains("car-b")),
            "{word}: {wrong:?}"
        );
    }
}

#[test]
fn a_count_that_falls_still_passes() {
    let tree = Tree::new(&[(
        "car-a",
        "src/lib.rs",
        "fn f() -> Py<u8> { Ok(1) }\nfn g() -> Py<u8> { Ok(2) }\n",
    )]);
    let baseline = baseline_of(&tree.found());
    tree.put("car-a", "src/lib.rs", "fn f() -> Py<u8> { Ok(1) }\n");
    assert!(findings(&baseline, &tree.found()).is_empty());
}

#[test]
fn a_crate_missing_from_the_list_fails_the_ratchet() {
    let tree = Tree::new(&[("car-a", "src/lib.rs", "fn f() {}\n")]);
    let baseline = baseline_of(&tree.found());
    // A new crate, with no emulation in it at all: it still has to be listed.
    tree.put("car-new", "src/lib.rs", "fn n() {}\n");
    let wrong = findings(&baseline, &tree.found());
    assert!(
        wrong
            .iter()
            .any(|each| each.contains("car-new") && each.contains("not in the baseline")),
        "{wrong:?}"
    );
    // And one the list has but the tree no longer does (renamed, split, deleted).
    let tree = Tree::new(&[
        ("car-a", "src/lib.rs", "fn f() {}\n"),
        ("car-b", "src/lib.rs", "fn g() {}\n"),
    ]);
    let baseline = baseline_of(&tree.found());
    std::fs::remove_dir_all(tree.0.join("crates").join("car-b")).expect("remove a crate");
    let wrong = findings(&baseline, &tree.found());
    assert!(
        wrong
            .iter()
            .any(|each| each.contains("car-b") && each.contains("not in the tree")),
        "{wrong:?}"
    );
}

#[test]
fn a_workspace_the_baseline_does_not_know_fails_the_ratchet() {
    let tree = Tree::new(&[("car-a", "src/lib.rs", "fn f() {}\n")]);
    let baseline = baseline_of(&tree.found());
    let found = vec![("elsewhere".to_owned(), scan(&tree.0).expect("scan"))];
    let wrong = findings(&baseline, &found);
    assert!(
        wrong.iter().any(|each| each.contains("elsewhere")),
        "{wrong:?}"
    );
}

#[test]
fn a_baseline_of_other_words_is_refused() {
    let tree = Tree::new(&[("car-a", "src/lib.rs", "fn f() {}\n")]);
    let text =
        baseline_text("abc123", "PROVISIONAL", &tree.found()).replace("\"Raised\"", "\"Raisedd\"");
    let refused = read_baseline(&text).expect_err("a refusal");
    assert!(refused.contains("write it again"), "{refused}");
}

#[test]
fn the_baseline_text_reads_back_what_was_counted() {
    let tree = Tree::new(&[
        (
            "car-a",
            "src/lib.rs",
            "unsafe fn f() {}\nfn g() -> Py<u8> { Err(\"TypeError\") }\n",
        ),
        ("car-b", "src/lib.rs", "fn h() {}\n"),
    ]);
    let found = tree.found();
    let baseline = baseline_of(&found);
    assert_eq!(baseline.base, "abc123");
    assert_eq!(baseline.status, "PROVISIONAL");
    assert_eq!(baseline.workspaces["standard"], found[0].1);
    assert_eq!(baseline.workspaces["standard"]["car-a"], [1, 0, 1, 1]);
    assert_eq!(TOKENS.len(), 4);
}

// ---------------------------------------------------------------------------------------------- where it runs

#[test]
fn the_workspace_is_found_from_where_the_program_runs() {
    let tree = Tree::new(&[("car-harness", "src/lib.rs", "fn f() {}\n")]);
    let nested = tree.0.join("crates").join("car-harness").join("src");
    assert_eq!(find_workspace(&nested), Some(tree.0.clone()));
    assert_eq!(find_workspace(&tree.0), Some(tree.0.clone()));
    // From the repository's root, the `src/rust/` folder inside it.
    let repository = Tree(tree.0.join("repository"));
    repository.put("car-harness", "src/lib.rs", "fn f() {}\n");
    let inside = repository.0.join("src").join("rust");
    std::fs::create_dir_all(&inside).expect("rust folder");
    std::fs::rename(repository.0.join("crates"), inside.join("crates")).expect("move crates");
    assert_eq!(find_workspace(&repository.0), Some(inside));
    // Nothing above a folder with no workspace in it.
    let empty = tree.0.join("empty");
    std::fs::create_dir_all(&empty).expect("empty folder");
    assert_ne!(find_workspace(&empty), Some(empty.clone()));
}

#[test]
fn the_program_names_no_source_path_of_the_checkout() {
    // The rebuild check scans every program for the builder's paths and builds it in two folders: a program that read its
    // own source folder's name out of the build (`env!("CARGO_MANIFEST_DIR")`: `<checkout>\rust\crates\car-harness`) would
    // fail both. (build.rs's OUT_DIR, under target/, is the opener's own and is not a source path.)
    let program = std::fs::read(env!("CARGO_BIN_EXE_car-harness")).expect("the built car-harness");
    let crates = rust_root().join("crates").to_string_lossy().into_owned();
    for spelling in [
        crates.clone(),
        crates.replace(std::path::MAIN_SEPARATOR, "/"),
    ] {
        let found = program
            .windows(spelling.len())
            .any(|window| window.eq_ignore_ascii_case(spelling.as_bytes()));
        assert!(!found, "car-harness carries the source path {spelling}");
    }
}
