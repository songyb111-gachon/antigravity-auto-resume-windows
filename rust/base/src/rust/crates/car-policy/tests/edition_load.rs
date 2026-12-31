//! Seat covcases (COVERAGE.md T1 #8): `edition::load`, the plug an installation runs with, held to `edition.py`'s `load`
//! arm by arm. No diff can ask the reference this: Python imports the advanced package where Rust is handed the
//! advanced crate's factory (D2), so the reference's answers are written here from `edition.py` v0.6.26:
//!
//! * no advanced package beside core's (or one whose first `__init__` is not the source one) - NULL;
//! * the package beside it but nothing to import (Rust: no factory in this binary) - DamagedPlug(IMPORT_FAILED);
//! * `PLUG_API` not core's - DamagedPlug(API_MISMATCH);
//! * `create` raising (Rust: an error or a panic) - DamagedPlug(FACTORY_FAILED);
//! * `create` making no plug of the advanced edition, or a DamagedPlug - DamagedPlug(FACTORY_FAILED);
//! * else the plug made, as it is.
//!
//! and `shown`: NOT_LOADED for a damaged plug, else the edition that runs.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use car_policy::plug::edition::{ADVANCED_PACKAGE, Factory, NOT_LOADED, load, shown};
use car_policy::plug::{DamagedPlug, Edition, HookFailed, PLUG_API, Plug, PlugFailure};

static FOLDERS: AtomicUsize = AtomicUsize::new(0);

/// A scratch `src` folder of this test's own: with the advanced package's folder and the `__init__` files named.
fn src(inits: &[&str]) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "car-policy-edition-load-{}-{}",
        std::process::id(),
        FOLDERS.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("codex_auto_resume")).unwrap();
    if !inits.is_empty() {
        let package = folder.join(ADVANCED_PACKAGE);
        std::fs::create_dir_all(&package).unwrap();
        for suffix in inits {
            std::fs::write(package.join(format!("__init__{suffix}")), b"").unwrap();
        }
    }
    folder
}

struct Advanced;
impl Plug for Advanced {
    fn edition(&self) -> Edition {
        Edition::Advanced
    }
}

struct Standard;
impl Plug for Standard {}

fn advanced() -> Result<Box<dyn Plug>, HookFailed> {
    Ok(Box::new(Advanced))
}
fn standard() -> Result<Box<dyn Plug>, HookFailed> {
    Ok(Box::new(Standard))
}
fn damaged() -> Result<Box<dyn Plug>, HookFailed> {
    Ok(Box::new(DamagedPlug {
        reason: PlugFailure::Shadowed,
    }))
}
fn raising() -> Result<Box<dyn Plug>, HookFailed> {
    Err(HookFailed)
}
fn panicking() -> Result<Box<dyn Plug>, HookFailed> {
    std::panic::resume_unwind(Box::new("the factory broke"))
}

fn factory(create: fn() -> Result<Box<dyn Plug>, HookFailed>) -> Factory {
    Factory {
        api: PLUG_API,
        create,
    }
}

#[test]
fn the_standard_edition_runs_null_whatever_it_is_handed() {
    let good = factory(advanced);
    for inits in [&[][..], &[".pyc"][..], &[".pyd", ".py"][..], &[".pyw"][..]] {
        let folder = src(inits);
        for handed in [None, Some(&good)] {
            let plug = load(&folder, handed);
            assert!(
                plug.is_null(),
                "{inits:?}: an installation without the package is NULL"
            );
            assert_eq!(plug.held().damaged(), None);
            assert_eq!(shown(&plug), "standard");
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
    // a folder that is not there is no installation of the advanced edition either
    let plug = load(
        &std::env::temp_dir().join("car-policy-edition-load-nowhere"),
        Some(&good),
    );
    assert!(plug.is_null());
}

#[test]
fn an_advanced_installation_whose_plug_cannot_be_made_is_damaged_and_says_why() {
    let folder = src(&[".py", ".pyc"]);
    let cases: Vec<(Option<Factory>, PlugFailure)> = vec![
        (None, PlugFailure::ImportFailed),
        (
            Some(Factory {
                api: PLUG_API + 1,
                create: advanced,
            }),
            PlugFailure::ApiMismatch,
        ),
        (
            Some(Factory {
                api: 0,
                create: advanced,
            }),
            PlugFailure::ApiMismatch,
        ),
        (Some(factory(raising)), PlugFailure::FactoryFailed),
        (Some(factory(panicking)), PlugFailure::FactoryFailed),
        (Some(factory(standard)), PlugFailure::FactoryFailed),
        (Some(factory(damaged)), PlugFailure::FactoryFailed),
    ];
    for (handed, reason) in cases {
        let plug = load(&folder, handed.as_ref());
        assert!(
            !plug.is_null(),
            "{reason:?}: never NULL for an advanced installation"
        );
        assert_eq!(plug.held().damaged(), Some(reason));
        // domain/plug.py DamagedPlug: edition ADVANCED, badge "Advanced - not loaded"; it answers every hook as NULL
        assert_eq!(plug.edition(), Edition::Advanced);
        assert_eq!(plug.badge(), "Advanced - not loaded");
        assert_eq!(shown(&plug), NOT_LOADED);
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn an_advanced_installation_runs_the_plug_its_factory_made() {
    let folder = src(&[".py"]);
    let plug = load(&folder, Some(&factory(advanced)));
    assert!(!plug.is_null());
    assert_eq!(plug.held().damaged(), None);
    assert_eq!(plug.edition(), Edition::Advanced);
    assert_eq!(shown(&plug), "advanced");
    let _ = std::fs::remove_dir_all(&folder);
}
