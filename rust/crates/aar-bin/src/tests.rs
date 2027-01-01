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
