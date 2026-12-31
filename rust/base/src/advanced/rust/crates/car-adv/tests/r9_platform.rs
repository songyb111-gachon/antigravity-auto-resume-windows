//! The real registry and the shared replacement installer meet above the platform crate.
//! One process for this test binary's own replacement hook.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use car_adv_codex::codex::authfile;
use car_adv_platform::credentials::{SecretError, Secrets};
use car_adv_policy::registry::{Registry, definitions};
use car_adv_store::state::seam::accounts;
use car_machine::json::Value;
use car_platform::credman::Memory;

#[test]
fn secrets_borrow_the_callers_registry() {
    let registry = Registry::new(definitions()).expect("registry");
    let secrets = Secrets::new(&registry, Arc::new(Memory::default()));
    let name = Value::from("salt");
    assert_eq!(
        secrets.target("account_switch", &name),
        Ok("CodexAutoResume/advanced/account_switch/salt".into())
    );
    assert_eq!(
        secrets.read("nobody", &name),
        Err(SecretError("unknown capability"))
    );
}

#[test]
fn one_refusal_precedes_both_replacements_and_nothing_is_left_beside_the_original() {
    let directory = std::env::temp_dir().join(format!("car-r9-replace-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("original");
    std::fs::write(&path, b"old").unwrap();
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    authfile::install_replace_fault(Box::new(|| {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Some(std::io::Error::other("refused before replacement"))
    }));
    let auth = authfile::write_atomic(&path, b"new", &car_adv_platform::credentials::SystemTokens);
    assert_eq!(
        auth,
        Err(authfile::Fault::new(
            "OSError",
            "refused before replacement"
        ))
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    let host = car_adv_codex::codex::live_profiles::Windows {
        directory: directory.clone(),
    };
    assert_eq!(
        accounts::write_atomic(&host, &path, b"new"),
        Err(accounts::Failure("refused before replacement".into()))
    );
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    assert_eq!(std::fs::read(&path).unwrap(), b"old");
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(directory).unwrap();
}
