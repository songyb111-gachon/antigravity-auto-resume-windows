//! Seat smallbeh (beta.2's acceptance finding 2): where a program built in a source tree finds its installation.

use super::*;

fn scratch(name: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("car-adv-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    base
}

fn package(src: &Path) {
    std::fs::create_dir_all(src.join(PACKAGE).join("locales")).unwrap();
    std::fs::write(src.join(PACKAGE).join("__init__.py"), "").unwrap();
}

/// A tree as the repository lays it out: the manifest and core's package at the top, the advanced package in
/// `src\advanced\src`, the two cargo workspaces' programs under `src\rust\target` and `src\advanced\rust\target`.
fn tree(base: &Path) -> PathBuf {
    let tree = base.join("checkout");
    std::fs::create_dir_all(tree.join(".codex-plugin")).unwrap();
    std::fs::write(
        tree.join(".codex-plugin").join("plugin.json"),
        r#"{"name": "codex-auto-resume", "version": "9.8.7-beta.6"}"#,
    )
    .unwrap();
    std::fs::create_dir_all(tree.join("src").join("codex_auto_resume")).unwrap();
    package(&tree.join("src").join("advanced").join("src"));
    tree
}

#[test]
fn a_program_built_in_a_source_tree_finds_the_tree_its_version_and_its_package() {
    let base = scratch("source-tree");
    let tree = tree(&base);
    for program in [
        tree.join(r"src\advanced\rust\target\release\codex-auto-resume.exe"),
        tree.join(r"src\advanced\rust\target\debug\deps\car_adv-0123.exe"),
        tree.join(r"src\rust\target\release\codex-auto-resume.exe"),
    ] {
        assert_eq!(project_root_of(&program), tree, "{}", program.display());
    }
    assert_eq!(
        car_config::codex::version(&tree.to_string_lossy(), &mut |_| {}),
        "9.8.7-beta.6"
    );
    assert_eq!(
        package_src(&tree),
        tree.join("src").join("advanced").join("src")
    );
    assert_eq!(
        locales(&tree),
        tree.join(r"src\advanced\src").join(PACKAGE).join("locales")
    );
    // The plug's look finds the package there: the factory is called (the m2b-try run found no `measure`).
    let mut made = false;
    let _ = load(&package_src(&tree), car_policy::plug::PLUG_API, || {
        made = true;
        Box::new(car_policy::plug::NullPlug)
    });
    assert!(made, "the advanced package of a source tree is looked at");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn an_installation_and_anything_else_keep_the_folder_above_bin() {
    let base = scratch("installation");
    let app = base.join("home").join("app");
    std::fs::create_dir_all(app.join(".codex-plugin")).unwrap();
    std::fs::write(
        app.join(".codex-plugin").join("plugin.json"),
        r#"{"version": "1.2.3"}"#,
    )
    .unwrap();
    std::fs::create_dir_all(app.join("src").join("codex_auto_resume")).unwrap();
    package(&app.join("src"));
    assert_eq!(
        project_root_of(&app.join(r"bin\codex-auto-resume.exe")),
        app
    );
    assert_eq!(package_src(&app), app.join("src"));
    assert_eq!(locales(&app), app.join("src").join(PACKAGE).join("locales"));
    // A `target` folder outside a cargo workspace, or a workspace of a tree with no manifest, is no source tree.
    let tree = tree(&base);
    let elsewhere = base.join(r"target\release\codex-auto-resume.exe");
    assert_eq!(project_root_of(&elsewhere), base.join("target"));
    std::fs::remove_file(tree.join(".codex-plugin").join("plugin.json")).unwrap();
    let program = tree.join(r"src\advanced\rust\target\release\codex-auto-resume.exe");
    assert_eq!(
        project_root_of(&program),
        tree.join(r"src\advanced\rust\target")
    );
    assert_eq!(
        package_src(&tree.join(r"src\advanced\rust\target")),
        tree.join(r"src\advanced\rust\target\src")
    );
    let _ = std::fs::remove_dir_all(&base);
}

/// The Backend the usage meter, the account cards and the automatic check make, and the account sessions, carry
/// the product's version: `config.version()` of the installation (or this test's source tree), where they read
/// `app\bin`'s missing manifest and said "unknown" (the automatic check's records with it).
#[test]
fn the_live_discovery_and_the_account_sessions_carry_the_products_version() {
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\..\..\..\.codex-plugin\plugin.json");
    let tree = manifest.parent().and_then(Path::parent).unwrap();
    let expected = car_config::codex::version(&tree.to_string_lossy(), &mut |_| {});
    assert_ne!(expected, "unknown", "this test runs in the source tree");
    assert_eq!(version(), expected);
    let discovered = crate::codex::kept::live(|discovery| discovery.product_version.clone());
    assert_eq!(discovered, expected);
    let base = scratch("account-version");
    let env = |name: &str| match name {
        "USERPROFILE" | "HOME" => Some(base.to_string_lossy().into_owned()),
        _ => None,
    };
    let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
    let paths = Paths::new(Some(&base.to_string_lossy()), "", &env, os).expect("paths");
    assert_eq!(
        crate::codex::account::Live::new(&paths).product_version,
        expected
    );
    let _ = std::fs::remove_dir_all(&base);
}
