//! Installed spellings frozen before moving the constants. Use the real path, lock and marker builders.
use car_config::paths::{Links, Os, Paths};
use car_machine::{app::ids::ProductId, domain::ids, json::Value};
use std::{fs, path::Path, sync::Arc};

// The platform file needs only these four operations. All inputs are already resolved.
// A missing caller-supplied root must never fall back to a real profile.
mod paths {
    pub fn sha256_hex(data: &[u8]) -> String {
        car_machine::hash::hex(&car_machine::hash::sha256(data))
    }
    pub fn identity_text(path: &str) -> String {
        path.to_owned()
    }
    pub fn pathlib_text(path: &str) -> String {
        path.to_owned()
    }
    pub fn path_home_identity() -> String {
        path_home()
    }
    pub fn path_home() -> String {
        panic!("no profile in an identity test")
    }
}

#[allow(dead_code)]
#[path = "../../car-platform/src/names.rs"]
mod platform;

#[test]
fn watcher_objects_and_lock_files() {
    if !car_config::names::IS_CODEX {
        return;
    }
    let (home, name) = ("user", "state");
    assert_eq!(platform::INSTALL_LOCK, r"Local\CodexAutoResume.Install");
    assert_eq!(
        platform::mutex_name_for(home, name),
        "Local\\codex-auto-resume-5c084418f00eb459e9f7556f201d9735c65ab2673f65795a63f028e390e3cab4"
    );
    assert_eq!(
        platform::stop_name_for(home, name),
        "Local\\codex-auto-resume-stop-11a4690a875fa648dc45d4ad4cc970d7058eca9777e1a7ff16fe2df504963195"
    );
    assert_eq!(
        platform::wake_name_for(home, name),
        "Local\\codex-auto-resume-wake-251685adad63993c571b294b1ad9ae06a1d4f81846cea51e635ceb82e85b439b"
    );
    assert_eq!(
        platform::demo_name_for(home, name),
        "Local\\codex-auto-resume-demo-bba2c5ece1a88da19693b9041eb5c05f25e68e1ff35ebd2eb5e8fcc16ce7a91f"
    );
    assert_eq!(
        platform::identity_lock_path("base", "volume-file"),
        Path::new(r"base\id-volume-file.lock")
    );
    assert_eq!(
        platform::home_lock_path("state", Some("base")).unwrap(),
        Path::new(r"base\4ba69735ca53765ed6a709edb56c6ea236b7193a3b29a6b390c346f0f4340e4e.lock")
    );
}

#[test]
fn both_published_markers_and_the_client_id() {
    if !car_config::names::IS_CODEX {
        return;
    }
    let product = car_config::PRODUCT;
    assert_eq!(product.id, ProductId::Codex);
    assert_eq!(product.name, "Codex Auto Resume");
    assert_eq!(product.app, "Codex");
    assert_eq!(
        product.repository,
        "songyb111-gachon/codex-auto-resume-windows"
    );
    assert_eq!(product.id.marker_prefix(), car_config::names::MARKER);
    let key = "0123456789abcdef".repeat(4);
    let short = "[codex-auto-resume:0123456789abcdef]";
    let full = format!("[codex-auto-resume:{key}]");
    assert_eq!(ProductId::Codex.slug(), "codex-auto-resume");
    assert_eq!(ProductId::Codex.marker_prefix(), "[codex-auto-resume:");
    assert_eq!(ids::record_markers(&key), [short, &full]);
    for word in [short, &full] {
        assert!(ids::is_marker(&Value::from(word)));
        assert!(!ids::is_marker(&Value::from(
            word.replace("codex", "grok").as_str()
        )));
    }
    assert_eq!(
        ids::continuation_client_id(&key),
        "f450058f-5e1f-50b6-9492-d50c1a06f1dc"
    );
    assert_eq!(ids::codex_app_family(), "OpenAI.Codex_2p2nqsd0c76g0");
}

#[derive(Debug)]
struct Plain;
impl Links for Plain {
    fn is_symlink(&self, path: &Path) -> bool {
        path.is_symlink()
    }
}

#[test]
fn the_same_installation_and_only_its_files() {
    if !car_config::names::IS_CODEX {
        return;
    }
    let root = std::env::current_dir()
        .unwrap()
        .join(format!("snapshot-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let base = root.to_str().unwrap();
    let p = Paths::new(
        None,
        base,
        &|key| (key == "CODEX_AUTO_RESUME_HOME").then(|| base.to_owned()),
        Os::here(false, Arc::new(Plain)),
    )
    .unwrap();
    assert_eq!(Path::new(&p.home), root);
    assert!(!p.owns_home().unwrap());
    let runtime = root.join("runtime.json");
    // A crash between writes must not turn a record for another installation into proof.
    fs::write(&runtime, br#"{"home":"#).unwrap();
    assert!(!p.owns_home().unwrap());
    let escaped = base.replace('\\', "\\\\");
    fs::write(&runtime, format!(r#"{{"home":"{escaped}\\other"}}"#)).unwrap();
    assert!(!p.owns_home().unwrap());
    fs::write(&runtime, format!(r#"{{"home":"{escaped}"}}"#)).unwrap();
    assert!(p.owns_home().unwrap());
    fs::rename(&runtime, root.join("runtime.old")).unwrap();
    assert!(!p.owns_home().unwrap());
    assert!(p.claim_home());
    p.ensure().unwrap();
    for folder in ["", "config", "logs"] {
        let file = root.join(folder).join(".owned-by-codex-auto-resume");
        assert_eq!(fs::read(file).unwrap(), b"Created by codex-auto-resume. Deleting this file makes `uninstall` skip this directory.\r\n");
    }
    for (actual, expected) in [
        (&p.settings_file, r"config\settings.json"),
        (&p.compat_report_file, r"config\compatibility.json"),
        (&p.compat_cache_file, r"config\compat-cache.json"),
        (&p.failure_seen_file, r"config\failure-seen.json"),
        (&p.status_file, r"config\status.json"),
        (&p.self_check_file, r"config\selfcheck.json"),
        (&p.split_chains_file, r"config\split-chains.json"),
        (&p.codex_layout_file, r"config\codex-layout.json"),
        (&p.power_action_file, r"config\power-action.json"),
        (&p.once_words_file, r"config\once-words.json"),
        (&p.edition_left_file, r"config\edition-left.txt"),
        (&p.advanced_dir, r"config\advanced"),
        (&p.accounts_dir, r"accounts"),
        (&p.log_file, r"logs\auto-resume.log"),
        (&p.error_log, r"logs\errors.log"),
        (&p.codex_start_log, r"logs\codex-start.log"),
        (&p.icon_file, r"codex-auto-resume.ico"),
        (&p.state_dir, "config"),
        (&p.logs_dir, "logs"),
        (&p.entry_script, r"src\auto_resume.py"),
    ] {
        assert_eq!(Path::new(actual), root.join(expected));
    }
    let state = root.join("config");
    let log = root.join("logs");
    for name in [
        "codex-layout.42.tmp",
        "grok-layout.42.tmp",
        "codex-layout.0.tmp",
    ] {
        fs::write(state.join(name), b"").unwrap();
    }
    fs::write(log.join("auto-resume.log.4"), b"").unwrap();
    fs::write(log.join("other.log"), b"").unwrap();
    let files = p.owned_state_files();
    let named = |name: &str| files.iter().any(|s| Path::new(s) == state.join(name));
    assert!(named("codex-layout.42.tmp"));
    assert!(!named("grok-layout.42.tmp"));
    assert!(!named("codex-layout.0.tmp"));
    assert_eq!(p.owned_log_files().len(), 2);
    assert!(
        p.owned_log_files()
            .iter()
            .any(|s| Path::new(s) == log.join("auto-resume.log.4"))
    );
    fs::rename(
        state.join(".owned-by-codex-auto-resume"),
        state.join(".owned-by-grok-auto-resume"),
    )
    .unwrap();
    assert!(p.owned_state_files().is_empty());
    fs::remove_dir_all(root).unwrap();
}
