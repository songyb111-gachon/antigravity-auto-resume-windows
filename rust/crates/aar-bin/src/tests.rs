use super::*;
use car_bin::argparse::Exit;
use car_platform::names::{mutex_name_for, watcher_names};

fn cli(args: &[&str]) -> Result<Namespace, Exit> {
    parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

#[test]
fn public_options_reach_the_core_slots() {
    let args = cli(&[
        "--home",
        "product",
        "--antigravity-home=desktop",
        "--agy-exe",
        "named",
        "run",
        "--once",
    ])
    .unwrap();
    assert_eq!(args.get("home").text(), Some("product"));
    assert_eq!(args.get("codex_home").text(), Some("desktop"));
    assert_eq!(args.get("codex_exe").text(), Some("named"));
    assert!(args.get("once").on());
}

#[test]
fn help_lists_the_desktop_command() {
    let Err(Exit::Help(text)) = cli(&["--help"]) else {
        panic!()
    };
    assert!(text.contains(",compat,") && text.contains("    compat "));
    assert!(text.split_whitespace().collect::<Vec<_>>().join(" ").contains(
        r"explicit agy.exe, which the quota is read with (default: ANTIGRAVITY_AUTO_RESUME_AGY_EXE, then %LOCALAPPDATA%\agy\bin, then PATH)"
    ), "{text}");
    assert!(text.contains("--agy-exe") && text.contains("--antigravity-home"));
}

#[test]
fn compatibility_is_an_exact_command() {
    let args = cli(&["--quiet", "--home", "compat", "compat", "--json"]).unwrap();
    assert_eq!(args.get("command").text(), Some("compat"));
    assert_eq!(args.get("home").text(), Some("compat"));
    assert!(args.get("json").on() && args.get("live").on());
    assert_eq!(
        cli(&["--home", "compat", "status"])
            .unwrap()
            .get("command")
            .text(),
        Some("status")
    );
    assert!(cli(&["compat", "install"]).is_err());
    assert!(cli(&["--home", "compat"]).is_err());
    assert!(cli(&["--quiet", "status", "compat"]).is_err());
    assert!(cli(&["compat", "--import"]).is_err());
    assert_eq!(
        cli(&["compat", "--import", "data"])
            .unwrap()
            .get("import_file")
            .text(),
        Some("data")
    );
}

#[test]
fn plain_commands_do_not_select_setup() {
    for word in [
        "enable", "disable", "cancel", "pending", "logs", "doctor", "stop", "status",
    ] {
        assert!(roles::setup_commands().contains(&word));
        assert!(cli_word(word));
    }
    for word in ["bridge", "mcp", "setup", "verify-home", "watcher-running"] {
        assert!(!cli_word(word));
    }
}

#[test]
fn mcp_selects_the_product_server() {
    let roles = extra();
    let role = roles.iter().find(|r| r.word == "mcp").unwrap();
    assert!(std::ptr::fn_addr_eq(role.run, mcp::serve as roles::RoleFn));
}

#[test]
fn scratch_mutex_uses_both_paths() {
    let profile = PathBuf::from(env::var_os("USERPROFILE").unwrap());
    assert!(profile.to_string_lossy().contains("scratch"));
    let state = profile.join("product/config");
    let state = state.to_str().unwrap();
    let object = watcher_names(state).unwrap();
    let account = car_platform::paths::identity_text(profile.to_str().unwrap());
    assert_eq!(object.mutex, mutex_name_for(&account, state));
    assert_ne!(object.mutex, mutex_name_for(&account, "other"));
    assert_ne!(object.mutex, mutex_name_for("other", state));
}

#[test]
fn default_parts_use_the_named_desktop() {
    let home = env::var("ANTIGRAVITY_HOME").unwrap();
    assert!(home.contains("scratch"));
    assert_eq!(parts().home(), home);
    let explicit = PathBuf::from(&home).join("override");
    let product = Antigravity::with_quota(finder::approved(None)).with_desktop(explicit.clone());
    assert_eq!(
        car_control::parts::Parts::home(&product),
        explicit.to_str().unwrap()
    );
}

#[test]
fn named_paths_cli_refusal_and_desktop_facts() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join("target/scratch")
        .join(format!("bin-named-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let product = base.join("product");
    let named_home = base.join("named");
    let agy_file = base.join("named-agy/agy.exe");
    std::fs::create_dir_all(&named_home).unwrap();
    std::fs::create_dir_all(agy_file.parent().unwrap()).unwrap();
    std::fs::write(&agy_file, b"fixture").unwrap();

    let run_cli = |argv: &[&str]| {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let parsed = cli(argv).unwrap();
        let code = {
            let mut streams = Io {
                out: &mut out,
                err: &mut err,
                silent: false,
            };
            command(parsed, &mut streams)
        };
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    };

    // Missing --agy-exe exits 1 with exact error and never falls back to another executable.
    let gone = base.join("gone/agy.exe");
    let (code, _, err) = run_cli(&[
        "--home",
        product.to_str().unwrap(),
        "--quiet",
        "--agy-exe",
        gone.to_str().unwrap(),
        "status",
    ]);
    assert_eq!(code, 1);
    assert_eq!(err.trim(), "error: Configured agy.exe does not exist");

    let parse_obj = |text: &str| {
        car_machine::json::from_str(text)
            .unwrap()
            .into_object()
            .unwrap()
    };

    // Named --antigravity-home and --agy-exe reach `compat --json`.
    let (code, out, err) = run_cli(&[
        "--home",
        product.to_str().unwrap(),
        "--quiet",
        "--antigravity-home",
        named_home.to_str().unwrap(),
        "--agy-exe",
        agy_file.to_str().unwrap(),
        "compat",
        "--json",
    ]);
    assert_eq!(code, 0, "{err}");
    let view = parse_obj(&out);
    assert_eq!(
        PathBuf::from(car_machine::pyval::text(&view["home"]).unwrap()),
        std::fs::canonicalize(&named_home)
            .unwrap()
            .to_str()
            .unwrap()
            .strip_prefix(r"\\?\")
            .map(PathBuf::from)
            .unwrap_or_else(|| named_home.clone())
    );
    assert_eq!(view["agy_found"], car_machine::json::Value::Bool(true));

    // Remote UNC or legacy foreign --antigravity-home is refused before lookup and never falls back.
    for bad in [
        r"\\server\share\antigravity",
        r"C:\Users\Example User\.codex",
        r"C:\Users\Example User\.codex-auto-resume",
    ] {
        let mut parsed = cli(&[
            "--home",
            product.to_str().unwrap(),
            "--quiet",
            "--antigravity-home",
            bad,
            "compat",
            "--json",
        ])
        .unwrap();
        assert_eq!(prepare_named(&mut parsed), Ok(true), "{bad}");
        assert!(parsed.get("codex_home").text().is_none(), "{bad}");

        let (code, out, err) = run_cli(&[
            "--home",
            product.to_str().unwrap(),
            "--quiet",
            "--antigravity-home",
            bad,
            "compat",
            "--json",
        ]);
        assert_eq!(code, 0, "{bad}: {err}");
        let view = parse_obj(&out);
        assert_eq!(
            view["home"],
            car_machine::json::Value::Null,
            "{bad}: {view:?}"
        );
        assert_eq!(
            view["home_found"],
            car_machine::json::Value::Bool(false),
            "{bad}"
        );
    }

    // Diagnostics export carries compatibility (without home/identity) and compatibility_report.
    let export_path = base.join("diag.json");
    let (code, _, err) = run_cli(&[
        "--home",
        product.to_str().unwrap(),
        "--quiet",
        "--antigravity-home",
        named_home.to_str().unwrap(),
        "diagnostics",
        "--out",
        export_path.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "{err}");
    let exported = parse_obj(&std::fs::read_to_string(&export_path).unwrap());
    assert!(exported.contains_key("compatibility_report"));
    let car_machine::json::Value::Object(compat) = &exported["compatibility"] else {
        panic!("{exported:?}")
    };
    assert!(!compat.contains_key("home"));
    assert!(!compat.contains_key("identity"));

    // Doctor with multiple failures (unavailable home + unreadable history) names only the first in `health check`.
    let broken = base.join("broken-doctor");
    std::fs::create_dir_all(broken.join("config")).unwrap();
    let (code, out, err) = run_cli(&[
        "--home",
        broken.to_str().unwrap(),
        "--antigravity-home",
        r"\\server\share\antigravity",
        "doctor",
    ]);
    assert_eq!(code, 1, "out={out}\nerr={err}");
    assert!(out.contains("Antigravity home : unavailable"), "{out}");
    assert!(out.contains("local history    : unavailable"), "{out}");
    let summary = out
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or_else(|| panic!("empty doctor output; err={err}"));
    assert_eq!(
        summary, "health check     : problem - Antigravity home : unavailable",
        "{out}"
    );
    let _ = std::fs::remove_dir_all(&base);
}
