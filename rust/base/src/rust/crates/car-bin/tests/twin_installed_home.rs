//! Rust twin of what seat amend dropped from tests/test_single_rules.py on the Rust core (tests/tag_amendments.json
//! class W-d; DECISIONS.md "Two maintainer answers", 2026-12-01): InstalledHomeTests
//! `test_the_bridge_and_the_mcp_server_find_the_same_home` reads the home the bridge's and the MCP server's `Control`
//! mock was made with, which no output of the Rust product says (seat coreharness round 3). Held here: car-config's
//! `installed_home` answers the folder above `app` for an installed copy and nothing for a checkout, and car-bin's bridge
//! and MCP roles both run in process on tests/twin_machine's host with no `--home` (seat heldfix), their project root an
//! installation's `app` folder and then a checkout's: the state each opens is the installed home's, and for a checkout
//! the default home's - never the other one.

mod twin_machine;

use std::path::{Path, PathBuf};

use car_bin::cli::{Io, Machine};
use car_config::paths::installed_home;
use twin_machine::{Knobs, Recording, fresh, guards, machine};

#[test]
fn an_installed_copy_keeps_its_state_one_level_above_app_and_a_checkout_is_its_own_home() {
    assert_eq!(
        installed_home(r"C:\Users\ExampleUser\.codex-auto-resume\app").as_deref(),
        Some(r"C:\Users\ExampleUser\.codex-auto-resume")
    );
    assert_eq!(
        installed_home(r"C:\Users\ExampleUser\.codex-auto-resume\checkout"),
        None
    );
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// A role in process, no `--home`, its input `input`: the exit code and what it wrote.
fn role(
    run: fn(&Machine, &[String], &mut Io, &mut dyn std::io::Read) -> i32,
    machine: &Machine,
    words: &[&str],
    input: &str,
) -> (i32, String) {
    let all: Vec<String> = words.iter().map(|each| (*each).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = {
        let mut io = Io {
            out: &mut out,
            err: &mut err,
            silent: false,
        };
        run(machine, &all, &mut io, &mut input.as_bytes())
    };
    (code, String::from_utf8_lossy(&out).into_owned())
}

/// The state database of `home` (the default home for None).
fn database(machine: &Machine, home: Option<&str>) -> PathBuf {
    let paths = machine.paths(home).expect("the paths");
    Path::new(&paths.state_dir).join("state.sqlite")
}

const MCP_STATUS: &str = "{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"initialize\", \"params\": {}}\n\
    {\"jsonrpc\": \"2.0\", \"id\": 2, \"method\": \"tools/call\", \"params\": {\"name\": \"get_status\", \"arguments\": {}}}\n";

#[test]
fn the_bridge_and_the_mcp_server_find_the_same_home() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("installedhome");
    // The place as the product spells a home it resolves (`Path.resolve()` in v0.6.26: the long spelling), never TEMP's
    // 8.3 one such as a runner's RUNNER~1 - car-rust-integrate's lesson on the 8.3 TEMP.
    let long = std::fs::canonicalize(&place).unwrap();
    let long = long.to_string_lossy();
    let long = long.strip_prefix(r"\\?\").unwrap_or(&long).to_lowercase();
    type Role = fn(&Machine, &[String], &mut Io, &mut dyn std::io::Read) -> i32;
    let roles: [(&str, Role, &[&str], &str); 2] = [
        ("bridge", car_bin::roles::bridge, &["status"], ""),
        ("mcp", car_bin::roles::mcp, &[], MCP_STATUS),
    ];
    for (name, run, words, input) in roles {
        let someone = fresh(&place, &format!("someone-{name}"));
        let home = someone.join(".codex-auto-resume");
        let app = home.join("app");
        std::fs::create_dir_all(&app).unwrap();
        let checkout = home.join("checkout");
        std::fs::create_dir_all(&checkout).unwrap();
        for (root, expected) in [(&app, Some(text(&home))), (&checkout, None)] {
            let mut made = machine(Knobs::new(), Recording::new(), car_watcher::api::null, &[]);
            made.project_root = text(root);
            let default = database(&made, None);
            let spelled = text(&default).to_lowercase();
            assert!(
                spelled.starts_with(&text(&place).to_lowercase()) || spelled.starts_with(&long),
                "the default home is the scratch place's: {default:?}"
            );
            let installed = database(&made, Some(&text(&home)));
            for each in [&default, &installed] {
                let _ = std::fs::remove_dir_all(each.parent().unwrap());
            }
            let (code, out) = role(run, &made, words, input);
            assert_eq!(code, 0, "{name} {root:?}: {out}");
            let (opened, untouched) = match &expected {
                Some(_) => (&installed, &default),
                None => (&default, &installed),
            };
            assert!(opened.is_file(), "{name} {root:?} opened {opened:?}: {out}");
            assert!(
                !untouched.exists(),
                "{name} {root:?} left {untouched:?} alone"
            );
        }
    }
    twin_machine::nothing_else_reached(&place);
}
