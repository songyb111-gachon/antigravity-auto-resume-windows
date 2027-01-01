//! Row 15 end to end with real files: `antigravity_io::relay::plugin::plugin_copy`.
use antigravity_io::{
    nonce,
    relay::plugin::{PLUGIN_NAME, plugin_copy},
};
use app_antigravity::readiness::plugin::{Edition, PluginCopy};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
};

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap()
}

fn golden() -> Value {
    let raw = fs::read(repo().join("rust/crates/app-antigravity/tests/golden/plugin_relay.json"))
        .unwrap();
    serde_json::from_slice(&raw).unwrap()
}

struct Scratch(PathBuf);
impl Scratch {
    fn new(tag: &str) -> Self {
        let root = repo()
            .join("rust/target/scratch")
            .join(format!("{tag}-{}", nonce().unwrap()));
        fs::create_dir_all(&root).unwrap();
        Self(antigravity_io::home::resolved(&root).unwrap())
    }
    fn python(&self, flag: &str) -> Command {
        let mut cmd = Command::new(include!("../../python.in"));
        for key in ["HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA"] {
            cmd.env(key, &self.0);
        }
        cmd.creation_flags(0x0800_0000)
            .env("PYTHONUTF8", "1")
            .env(
                "PYTHONPATH",
                std::env::join_paths([repo().join("src"), repo().join("advanced/src")]).unwrap(),
            )
            .arg("-B")
            .arg(repo().join("rust/crates/app-antigravity/golden/export_plugin_relay.py"))
            .arg(flag)
            .arg(&self.0);
        cmd
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn junction(link: &Path, to: &Path) {
    // cmd reads a forward slash as a switch.
    let plain = |path: &Path| path.to_str().unwrap().replace('/', "\\");
    let made = Command::new("cmd")
        .creation_flags(0x0800_0000)
        .args(["/c", "mklink", "/J"])
        .arg(plain(link))
        .arg(plain(to))
        .output()
        .unwrap();
    assert!(made.status.success(), "mklink /J failed: {made:?}");
}

fn edition(word: &str) -> Edition {
    if word == "advanced" {
        Edition::Advanced
    } else {
        Edition::Standard
    }
}

fn copy_parts(found: PluginCopy) -> (&'static str, Option<&'static str>, bool) {
    match found {
        PluginCopy::Unreadable => ("unreadable", None, false),
        PluginCopy::Missing => ("missing", None, false),
        PluginCopy::OtherInstallation(ed) => ("other_installation", Some(ed.as_str()), false),
        PluginCopy::Present { edition, matches } => ("present", Some(edition.as_str()), matches),
    }
}

fn write_plugin(
    base: &Path,
    plugin_bytes: Option<&[u8]>,
    sidecar_bytes: Option<&[u8]>,
    create_folder: bool,
    file_as_folder: bool,
) {
    let target = base.join("config/plugins").join(PLUGIN_NAME);
    if file_as_folder {
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, b"not a dir").unwrap();
        return;
    }
    if create_folder {
        fs::create_dir_all(&target).unwrap();
    } else {
        fs::create_dir_all(target.parent().unwrap()).unwrap();
    }
    if let Some(bytes) = plugin_bytes {
        fs::write(target.join("plugin.json"), bytes).unwrap();
    }
    if let Some(bytes) = sidecar_bytes {
        let sidecar = target.join("sidecars/relay/sidecar.json");
        fs::create_dir_all(sidecar.parent().unwrap()).unwrap();
        fs::write(sidecar, bytes).unwrap();
    }
}

fn manifest(name: &str, ver: &str) -> Vec<u8> {
    json!({"name": name, "version": ver})
        .to_string()
        .into_bytes()
}

fn sidecar(ed: Option<&str>, home: Option<&str>) -> Vec<u8> {
    let mut env = serde_json::Map::new();
    if let Some(ed) = ed {
        env.insert("ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION".into(), json!(ed));
    }
    if let Some(home) = home {
        env.insert("ANTIGRAVITY_AUTO_RESUME_RELAY_HOME".into(), json!(home));
    }
    json!({"env": env}).to_string().into_bytes()
}

fn build_fixture_case(name: &str, root: &Path, product: &Path, other: &Path) -> Option<PathBuf> {
    let prod = product.to_str().unwrap();
    let other_str = other.to_str().unwrap();
    let gone = root.join("gone");
    let gone_str = gone.to_str().unwrap();
    let m_ok = manifest(PLUGIN_NAME, "0.1.2");
    let s_std = sidecar(Some("standard"), Some(prod));
    let s_adv = sidecar(Some("advanced"), Some(prod));
    let bom_m = [b"\xef\xbb\xbf".as_slice(), &m_ok].concat();
    let bom_s = [b"\xef\xbb\xbf".as_slice(), &s_std].concat();
    let mut big_s = s_std.clone();
    big_s.resize(64 * 1024 + 10, b' ');

    let (rel, p, sc, mk_dir, as_file) = match name {
        "unreadable_home_none" => return None,
        "whole_standard_match" | "whole_standard_mismatch" => {
            (".gemini", Some(m_ok), Some(s_std), true, false)
        }
        "whole_advanced_match" | "whole_advanced_mismatch" => {
            (".gemini", Some(m_ok), Some(s_adv), true, false)
        }
        "other_installation" => (
            ".gemini",
            Some(m_ok),
            Some(sidecar(Some("standard"), Some(other_str))),
            true,
            false,
        ),
        "missing_bound_target" => (
            ".gemini",
            Some(m_ok),
            Some(sidecar(Some("advanced"), Some(gone_str))),
            true,
            false,
        ),
        "relative_bound" => (
            ".gemini",
            Some(m_ok),
            Some(sidecar(Some("standard"), Some(r"relative\home"))),
            true,
            false,
        ),
        "unc_bound" => (
            ".gemini",
            Some(m_ok),
            Some(sidecar(Some("standard"), Some(r"\\server\share\app"))),
            true,
            false,
        ),
        "another_version_010" => (
            ".gemini",
            Some(manifest(PLUGIN_NAME, "0.1.0")),
            Some(s_std),
            true,
            false,
        ),
        "another_version_011" => (
            ".gemini",
            Some(manifest(PLUGIN_NAME, "0.1.1")),
            Some(s_std),
            true,
            false,
        ),
        "another_version_012" => (
            ".gemini",
            Some(manifest(PLUGIN_NAME, "0.1.2")),
            Some(s_adv),
            true,
            false,
        ),
        "another_version_999" => (
            ".gemini",
            Some(manifest(PLUGIN_NAME, "9.9.9")),
            Some(s_std),
            true,
            false,
        ),
        "missing_plugin" => (".gemini", None, None, false, false),
        "half_no_sidecar" => (".gemini", Some(m_ok), None, true, false),
        "half_no_plugin_json" => (".gemini", None, Some(s_std), true, false),
        "half_no_env" => (".gemini", Some(m_ok), Some(b"{}".to_vec()), true, false),
        "half_bad_edition" => (
            ".gemini",
            Some(m_ok),
            Some(sidecar(Some("other"), Some(prod))),
            true,
            false,
        ),
        "foreign_name" => (
            ".gemini",
            Some(manifest("foreign", "0.1.2")),
            Some(s_std),
            true,
            false,
        ),
        "foreign_file_as_folder" => (".gemini", None, None, false, true),
        "unreadable_malformed_plugin" => (".gemini", Some(b"{".to_vec()), Some(s_std), true, false),
        "unreadable_malformed_sidecar" => (".gemini", Some(m_ok), Some(b"{".to_vec()), true, false),
        "unreadable_bom_plugin" => (".gemini", Some(bom_m), Some(s_std), true, false),
        "unreadable_bom_sidecar" => (".gemini", Some(m_ok), Some(bom_s), true, false),
        "unreadable_oversize_sidecar" => (".gemini", Some(m_ok), Some(big_s), true, false),
        "unreadable_forbidden_codex" => (".codex/.gemini", Some(m_ok), Some(s_std), true, false),
        "unreadable_forbidden_cookies" => ("cookies/.gemini", Some(m_ok), Some(s_std), true, false),
        "allowed_user_gauthier" => ("Gauthier/.gemini", Some(m_ok), Some(s_std), true, false),
        other => panic!("unexpected golden case {other}"),
    };
    let base = root.join(format!("c_{name}")).join(rel);
    write_plugin(&base, p.as_deref(), sc.as_deref(), mk_dir, as_file);
    Some(base.join("antigravity"))
}

#[test]
fn plugin_copy_matches_python_golden_and_links_and_held_files() {
    let data = golden();
    let expected = data["plugin_copy"].as_array().unwrap();
    let s = Scratch::new("pcopy");
    let product = s.0.join("product");
    let other = s.0.join("other_product");
    fs::create_dir(&product).unwrap();
    fs::create_dir(&other).unwrap();

    for want in expected {
        let name = want["case"].as_str().unwrap();
        let inst = want["installed"].as_str().unwrap();
        let home = build_fixture_case(name, &s.0, &product, &other);
        let (state, copy, matches) =
            copy_parts(plugin_copy(home.as_deref(), &product, edition(inst)));
        assert_eq!(
            json!([state, copy, matches]),
            json!([want["state"], want["copy"], want["matches"]]),
            "case {name}"
        );
    }

    let m_ok = manifest(PLUGIN_NAME, "0.1.2");
    let s_std = sidecar(Some("standard"), Some(product.to_str().unwrap()));

    // Same installation matched via different letter casing.
    let upper_sc = sidecar(
        Some("standard"),
        Some(&product.to_str().unwrap().to_uppercase()),
    );
    let upper_base = s.0.join("c_upper/.gemini");
    write_plugin(&upper_base, Some(&m_ok), Some(&upper_sc), true, false);
    assert_eq!(
        plugin_copy(
            Some(&upper_base.join("antigravity")),
            &product,
            Edition::Standard
        ),
        PluginCopy::Present {
            edition: Edition::Standard,
            matches: true
        }
    );

    // Held sidecar.json (share_mode 0) reads as Unreadable rather than panicking.
    let held_base = s.0.join("c_held/.gemini");
    write_plugin(&held_base, Some(&m_ok), Some(&s_std), true, false);
    let sc_path = held_base
        .join("config/plugins")
        .join(PLUGIN_NAME)
        .join("sidecars/relay/sidecar.json");
    let lock = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&sc_path)
        .unwrap();
    assert_eq!(
        plugin_copy(
            Some(&held_base.join("antigravity")),
            &product,
            Edition::Standard
        ),
        PluginCopy::Unreadable
    );
    drop(lock);
    assert_eq!(
        plugin_copy(
            Some(&held_base.join("antigravity")),
            &product,
            Edition::Standard
        ),
        PluginCopy::Present {
            edition: Edition::Standard,
            matches: true
        }
    );
}

#[test]
fn plugin_copy_junctions_match_product_alias_and_refuse_plugin_walk_links() {
    let s = Scratch::new("pcopy-junc");
    let product = s.0.join("product");
    fs::create_dir(&product).unwrap();
    let m_ok = manifest(PLUGIN_NAME, "0.1.2");

    // Same installation matched through a junction to product.
    let alias = s.0.join("product_alias");
    junction(&alias, &product);
    let alias_sc = sidecar(
        Some("standard"),
        Some(&alias.to_str().unwrap().to_uppercase()),
    );
    let alias_base = s.0.join("c_alias/.gemini");
    write_plugin(&alias_base, Some(&m_ok), Some(&alias_sc), true, false);
    assert_eq!(
        plugin_copy(
            Some(&alias_base.join("antigravity")),
            &product,
            Edition::Standard
        ),
        PluginCopy::Present {
            edition: Edition::Standard,
            matches: true
        }
    );
    fs::remove_dir(&alias).unwrap();

    // Junction anywhere in the plugin walk makes the copy Unreadable.
    let outside = s.0.join("outside_dir");
    fs::create_dir(&outside).unwrap();
    for (tag, link_rel) in [
        ("gemini", ".gemini"),
        ("plugins", ".gemini/config/plugins"),
        ("folder", ".gemini/config/plugins/antigravity-auto-resume"),
        (
            "sidecars",
            ".gemini/config/plugins/antigravity-auto-resume/sidecars",
        ),
    ] {
        let root = s.0.join(format!("j_{tag}"));
        let link = root.join(link_rel);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        junction(&link, &outside);
        assert_eq!(
            plugin_copy(
                Some(&root.join(".gemini/antigravity")),
                &product,
                Edition::Standard
            ),
            PluginCopy::Unreadable,
            "junction at {tag}"
        );
        fs::remove_dir(&link).unwrap();
    }
}

#[test]
fn plugin_copy_live_parity_with_python_and_published_fixtures() {
    let s = Scratch::new("pcopy-live");
    let product = s.0.join("product");
    fs::create_dir(&product).unwrap();
    let mut specs = Vec::new();
    let mut expected_rust = Vec::new();

    for (tag, expected_ed) in [
        ("v0.1.0", "standard"),
        ("v0.1.1", "standard"),
        ("v0.1.2", "advanced"),
        ("v0.1.3", "advanced"),
        ("v0.1.4", "advanced"),
    ] {
        let src = repo()
            .join("rust/fixtures/published")
            .join(tag)
            .join("plugin")
            .join(PLUGIN_NAME);
        let base = s.0.join(format!("pub_{tag}/.gemini"));
        let p_bytes = fs::read(src.join("plugin.json")).unwrap();
        let mut sc: Value =
            serde_json::from_slice(&fs::read(src.join("sidecars/relay/sidecar.json")).unwrap())
                .unwrap();
        sc["env"]["ANTIGRAVITY_AUTO_RESUME_RELAY_HOME"] = json!(product.to_str().unwrap());
        write_plugin(
            &base,
            Some(&p_bytes),
            Some(&serde_json::to_vec(&sc).unwrap()),
            true,
            false,
        );
        let home = base.join("antigravity");
        for inst in ["standard", "advanced"] {
            let case = format!("{tag}_{inst}");
            let got = plugin_copy(Some(&home), &product, edition(inst));
            assert_eq!(
                got,
                PluginCopy::Present {
                    edition: edition(expected_ed),
                    matches: expected_ed == inst
                }
            );
            specs.push(json!({"case": case, "home": home.to_str().unwrap(), "installed": inst}));
            expected_rust.push((case, copy_parts(got)));
        }
    }

    fs::write(
        s.0.join("copy_spec.json"),
        serde_json::to_vec(&json!({"product": product.to_str().unwrap(), "cases": specs})).unwrap(),
    )
    .unwrap();
    let out = s.python("--exchange-copy").output().unwrap();
    assert!(
        out.status.success(),
        "python failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let py_results: Vec<Value> =
        serde_json::from_slice(&fs::read(s.0.join("copy_results.json")).unwrap()).unwrap();
    assert_eq!(py_results.len(), expected_rust.len());
    for ((case, (state, copy, matches)), py) in expected_rust.iter().zip(&py_results) {
        assert_eq!(py["case"].as_str(), Some(case.as_str()));
        assert_eq!(
            json!([state, copy, matches]),
            json!([py["state"], py["copy"], py["matches"]]),
            "{case}"
        );
    }
}
