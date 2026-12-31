//! The product's own world (seat S7.3d): what the advanced binaries hand the plug and the entry points where the
//! reference's modules took their defaults from the running installation.
//!
//! | here | the reference |
//! |---|---|
//! | [`plug`] | `edition.load(paths)` in an advanced installation: `plug.create(paths)` behind the package's look |
//! | [`options`] | `Runtime(paths)`'s and `Arming(state)`'s defaults: `REGISTRY`, `time.time`, `policy.read`, `CATALOGS` |
//! | [`edges::SystemEdges`] | the functions `arming.py` imports inside its methods (`seam::Edges`) |
//! | [`policy_reader`] | `policy.windows_reader` |
//! | [`project_root`] | `config.PROJECT_ROOT` (the folder above the running program's `bin`) |
//!
//! Every hand here reaches this PC (the registry, the Codex home, Credential Manager, the network through the
//! capabilities' own worlds); none is exercised by a test: the tests build [`options`]' pure parts over a scratch home
//! with stand-ins, and every diff runs the capabilities over their own scripted worlds.

/// What a measurement program that panicked ends with, as an uncaught exception ended pythonw.
pub const ROLE_RAISED: i32 = crate::codex::wmi_escape::ROLE_RAISED;

pub mod account_runner;
pub mod courier;
pub mod courier_runtime;
pub mod edges;
pub mod hook;
pub mod measuring;
pub mod surfaces;
pub mod world;
pub mod worlds;

use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use car_config::Paths;
use car_policy::plug::{Edition, Guarded, PlugFailure};

use crate::plug::{AdvancedPlug, PLUG_API};
use crate::policy::{Content, Found, Kind, Unreadable};
use crate::runtime::Options;
use crate::statement::Catalogs;

/// The advanced package's folder name in `app\src` (`edition.ADVANCED_PACKAGE`): its data (the catalogs, the
/// measurement records) ships there in the advanced archive, beside the stub `__init__.py` that tells the edition.
pub const PACKAGE: &str = car_policy::plug::edition::ADVANCED_PACKAGE;

pub use crate::codex::discovery::{project_root, project_root_of, version};

/// The folder the advanced package is looked for in: `<project_root>\src` (an installation's `app\src`, beside core's),
/// or a source tree's `src\advanced\src` where `src` has none and that one does (the reference found it on `sys.path`).
pub fn package_src(project_root: &Path) -> PathBuf {
    let src = project_root.join("src");
    let tree = project_root
        .join("src")
        .join(car_config::names::ADVANCED_DIR)
        .join("src");
    if !car_policy::plug::edition::beside(&src) && car_policy::plug::edition::beside(&tree) {
        tree
    } else {
        src
    }
}

/// `statement.DIRECTORY`: the package's own catalogs, `locales\<locale>.json`.
pub fn locales(project_root: &Path) -> PathBuf {
    package_src(project_root).join(PACKAGE).join("locales")
}

/// `registry.on_an_installation()`'s look, in the Rust build: never a bundled runtime. v0.6.26 found its bundled
/// Python at `<home>\runtime\python.exe` and offered python_choice, the one installation-only capability; a Rust
/// installation ships no Python - the `runtime\python.exe` there is car-legacy's stand-in, which runs only the command
/// lines earlier versions published - so python_choice keeps its definition and is never offered (P7 Q1 (a); DECISIONS.md
/// "The product's words say what is true of the Rust build (maintainer, 2026-12-05)"). The look answers here rather than in
/// `registry::on_an_installation`, which keeps the reference's meaning for a caller that says there is a runtime.
pub fn installed(_project_root: &Path) -> bool {
    false
}

/// `edition.load(paths)` of this build: NULL where the advanced package is not beside core's in `app\src` (the
/// standard edition), else this edition's plug for `paths` - or a DamagedPlug saying why it could not be made, so an
/// installation is never half loaded. Never fails.
pub fn plug(paths: &Paths) -> Guarded {
    plug_in(paths, &project_root())
}

/// [`plug`] for an installation whose `app` is `project_root`.
pub fn plug_in(paths: &Paths, project_root: &Path) -> Guarded {
    if car_machine::app::ids::ProductId::THIS != car_machine::app::ids::ProductId::Codex {
        return Guarded::null();
    }
    load(&package_src(project_root), PLUG_API, || {
        create(paths, project_root)
    })
}

/// `edition.load`'s steps after the look: the API number, then the factory, whose panic or non-advanced plug is
/// FACTORY_FAILED. `make` is only called when the package is there and the number agrees.
pub fn load(
    src: &Path,
    api: i64,
    make: impl FnOnce() -> Box<dyn car_policy::plug::Plug>,
) -> Guarded {
    if !car_policy::plug::edition::beside(src) {
        return Guarded::null();
    }
    if api != car_policy::plug::PLUG_API {
        return damaged(PlugFailure::ApiMismatch);
    }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(make)) {
        Ok(made) if made.damaged().is_none() && made.edition() == Edition::Advanced => {
            Guarded::new(made)
        }
        _ => damaged(PlugFailure::FactoryFailed),
    }
}

fn damaged(reason: PlugFailure) -> Guarded {
    Guarded::new(Box::new(car_policy::plug::DamagedPlug { reason }))
}

/// `plug.create(paths)`: the notice kinds registered, and the plug over the product's options (asked at the first
/// hook that needs its runtime).
fn create(paths: &Paths, project_root: &Path) -> Box<dyn car_policy::plug::Plug> {
    // The cards' live world, for the home this process runs (the reference's module defaults).
    surfaces::install(paths, project_root);
    let root = project_root.to_path_buf();
    let made_for = paths.clone();
    let plug: AdvancedPlug = crate::plug::create(
        paths.clone(),
        Box::new(move || options(&made_for, &root)),
        Box::new(|| car_config::Os::here(false, Arc::new(car_control::host::Probe))),
    );
    Box::new(plug)
}

/// What reads the Windows user's preferred UI languages (`l10n._windows_preferred`, GetUserPreferredUILanguages):
/// the seam an entry point fills with car-platform's reader (Integration 14: car-v0627-portfixb's function).
pub type LanguagesFn = fn() -> Vec<String>;

fn languages_cell() -> &'static std::sync::Mutex<Option<LanguagesFn>> {
    static READER: std::sync::OnceLock<std::sync::Mutex<Option<LanguagesFn>>> =
        std::sync::OnceLock::new();
    READER.get_or_init(|| std::sync::Mutex::new(None))
}

/// The entry point hands the reader of Windows' preferred UI languages.
pub fn install_windows_languages(read: LanguagesFn) {
    *languages_cell()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(read);
}

/// The Windows user's preferred UI languages, in order, as the installed reader answers them; none before one is
/// installed (English, never a guess - the reference's answer where the probe is unavailable).
pub fn windows_languages() -> Vec<String> {
    let read = *languages_cell()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    read.map_or_else(Vec::new, |read| read())
}

/// `statement.CATALOGS`: the package's catalogs, in the language core renders in (`l10n.current()`).
pub fn catalogs(project_root: &Path) -> Catalogs {
    let host = car_control::host::SystemHost::new(&project_root.to_string_lossy());
    Catalogs::new(
        locales(project_root),
        Box::new(move || {
            let environ = |name: &str| car_control::host::Host::environ(&host, name);
            let windows = windows_languages;
            car_words::l10n::current(&environ, &windows).to_owned()
        }),
    )
}

/// `time.time()`.
pub fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

/// `Runtime(paths)` with every default the reference takes: the shipped registry at the beta's statement revisions
/// (`registry::product`, seat rcnow; with the installation's own
/// capabilities where a bundled runtime stands beside `app`), `time.time`, `policy.read` over Windows' policy keys,
/// no view, measurements or live view handed in (the edges' defaults are read), the package's catalogs in the
/// language core renders in, the product's edges, the shipped `make` table with the entry points' live worlds,
/// Windows' random tokens, and `autocheck.tend` over this PC.
pub fn options(paths: &Paths, project_root: &Path) -> Options {
    let registry = Arc::new(
        crate::registry::product(installed(project_root)).unwrap_or_else(|_| {
            // The shipped definitions are held valid by their own tests; an empty registry is every capability gone.
            crate::registry::Registry::new(Vec::new()).unwrap_or_else(|_| unreachable_empty())
        }),
    );
    let edges: Arc<dyn crate::seam::Edges + Send + Sync> = Arc::new(edges::SystemEdges::new(
        paths.clone(),
        project_root,
        Arc::clone(&registry),
    ));
    let world = Arc::new(world::World::system(
        paths,
        project_root,
        Arc::new(catalogs(project_root)),
        edges,
    ));
    let check_world = Arc::clone(&world);
    let check_paths = paths.clone();
    Options {
        registry: Arc::clone(&registry),
        clock: Arc::new(now),
        policy: Arc::new(|| Ok(system_policy())),
        view: None,
        measured: None,
        live: None,
        catalogs: catalogs(project_root),
        edges: Box::new(edges::SystemEdges::new(
            paths.clone(),
            project_root,
            Arc::clone(&registry),
        )),
        maker: Arc::new(world::maker(Arc::clone(&world))),
        tokens: Arc::new(crate::credentials::SystemTokens),
        // `logging.getLogger(LOGGER_NAME)`: the watcher's logbook in the watcher's process, nothing elsewhere.
        log: Some(Arc::new(car_watcher::api::log)),
        auto_check: Some(Arc::new(move || {
            let _ = crate::autocheck::tend(&check_world.auto_check(), &check_paths, Arc::new(now));
        })),
    }
}

fn unreachable_empty() -> crate::registry::Registry {
    // `Registry::new(vec![])` cannot refuse (nothing to be duplicated or unknown): this is never reached.
    panic!("an empty registry was refused")
}

/// `policy.read()` with `windows_reader`: the policy in force now, the strictest where a key cannot be read.
pub fn system_policy() -> crate::policy::Policy {
    let registry = car_platform::registry::WinRegistry::current_user();
    crate::policy::read(&|hive, name| policy_reader(&registry, hive, name))
}

fn unreadable() -> Unreadable {
    Unreadable("the policy key could not be read".to_owned())
}

/// REG_MULTI_SZ, which car-platform's reader hands back as its bytes.
const TYPE_MULTI_SZ: u32 = 7;

/// `policy.windows_reader(hive, name)`: one value under `Software\Policies\CodexAutoResume` of HKLM or HKCU, opened
/// with KEY_READ alone; `Ok(None)` where it or its key is not there, `Unreadable` where the key is there and the open
/// or the read fails otherwise. A DWORD is DWORD, SZ and EXPAND_SZ are TEXT, MULTI_SZ a LIST, any other type OTHER.
pub fn policy_reader(
    registry: &dyn car_platform::registry::Registry,
    hive: &str,
    name: &str,
) -> Result<Option<Found>, Unreadable> {
    use car_platform::registry::{
        KEY_READ, Open, RegError, Root, TYPE_DWORD, TYPE_EXPAND_SZ, TYPE_SZ, Value,
    };
    let root = match hive {
        "HKLM" => Root::LocalMachine,
        "HKCU" => Root::CurrentUser,
        // `{...}[hive]` raises KeyError, which `read` takes as a reader that failed.
        _ => return Err(Unreadable(format!("KeyError: {hive:?}"))),
    };
    let key = match Open::read(registry, root, crate::policy::KEY, KEY_READ) {
        Ok(key) => key,
        Err(RegError::NotFound) => return Ok(None),
        Err(RegError::Other(_)) => return Err(unreadable()),
    };
    let (value, kind) = match key.query(name) {
        Ok(found) => found,
        Err(RegError::NotFound) => return Ok(None),
        Err(RegError::Other(_)) => return Err(unreadable()),
    };
    let kind = match kind {
        TYPE_DWORD => Kind::Dword,
        TYPE_SZ | TYPE_EXPAND_SZ => Kind::Text,
        TYPE_MULTI_SZ => Kind::List,
        _ => Kind::Other,
    };
    let value = match (kind, value) {
        (Kind::Dword, Value::Int(number)) => Content::Int(i64::from(number)),
        (Kind::Text, Value::Str(text)) => Content::Text(text),
        (Kind::List, Value::Bytes(bytes)) => Content::List(multi_sz(&bytes)),
        _ => Content::Other,
    };
    Ok(Some(Found { value, kind }))
}

/// winreg's REG_MULTI_SZ: the UTF-16 strings up to the first empty one (a lone surrogate is replaced: Rust's text
/// cannot hold one, where Python's can; AUDIT-v0628 "S7.3d").
pub fn multi_sz(bytes: &[u8]) -> Vec<String> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    units
        .split(|unit| *unit == 0)
        .take_while(|piece| !piece.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_platform::registry::{FakeRegistry, Root, Value};

    fn found(registry: &FakeRegistry, hive: &str, name: &str) -> Result<Option<Found>, Unreadable> {
        policy_reader(registry, hive, name)
    }

    #[test]
    fn the_reader_answers_as_windows_reader() {
        let registry = FakeRegistry::new();
        assert_eq!(found(&registry, "HKCU", "ForbidAdvanced"), Ok(None));
        let mut multi = Vec::new();
        for text in ["a", "b", "", "c"] {
            multi.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
            multi.extend([0, 0]);
        }
        registry.seed(
            Root::CurrentUser,
            crate::policy::KEY,
            &[
                ("ForbidAdvanced", Value::Int(1), 4),
                ("AllowedCapabilities", Value::Bytes(multi), TYPE_MULTI_SZ),
                ("ForceObserveOnly", Value::Str("1".into()), 1),
                ("Other", Value::Qword(7), 11),
            ],
        );
        let dword = found(&registry, "HKCU", "ForbidAdvanced").unwrap().unwrap();
        assert_eq!((dword.kind, dword.value), (Kind::Dword, Content::Int(1)));
        let list = found(&registry, "HKCU", "AllowedCapabilities")
            .unwrap()
            .unwrap();
        assert_eq!(
            (list.kind, list.value),
            (Kind::List, Content::List(vec!["a".into(), "b".into()]))
        );
        let text = found(&registry, "HKCU", "ForceObserveOnly")
            .unwrap()
            .unwrap();
        assert_eq!(
            (text.kind, text.value),
            (Kind::Text, Content::Text("1".into()))
        );
        let other = found(&registry, "HKCU", "Other").unwrap().unwrap();
        assert_eq!((other.kind, other.value), (Kind::Other, Content::Other));
        assert_eq!(found(&registry, "HKCU", "Missing"), Ok(None));
        assert_eq!(found(&registry, "HKLM", "ForbidAdvanced"), Ok(None));
        registry.deny_key(Root::LocalMachine, crate::policy::KEY);
        assert_eq!(
            found(&registry, "HKLM", "ForbidAdvanced"),
            Err(unreadable())
        );
        assert!(found(&registry, "HKXX", "ForbidAdvanced").is_err());
    }

    #[test]
    fn no_package_beside_core_is_the_standard_edition() {
        let base = std::env::temp_dir().join(format!("car-adv-product-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("app").join("src");
        std::fs::create_dir_all(&src).unwrap();
        let mut made = false;
        assert!(
            load(&src, car_policy::plug::PLUG_API, || {
                made = true;
                Box::new(car_policy::plug::NullPlug)
            })
            .is_null()
        );
        assert!(!made, "the factory is not called without the package");
        std::fs::create_dir_all(src.join(PACKAGE)).unwrap();
        std::fs::write(src.join(PACKAGE).join("__init__.py"), "").unwrap();
        let api = load(&src, car_policy::plug::PLUG_API + 1, || unreachable!());
        assert_eq!(api.held().damaged(), Some(PlugFailure::ApiMismatch));
        let panicked = load(&src, car_policy::plug::PLUG_API, || panic!("factory"));
        assert_eq!(panicked.held().damaged(), Some(PlugFailure::FactoryFailed));
        let standard = load(&src, car_policy::plug::PLUG_API, || {
            Box::new(car_policy::plug::NullPlug)
        });
        assert_eq!(standard.held().damaged(), Some(PlugFailure::FactoryFailed));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_runtime_beside_app_is_never_a_bundled_python_in_the_rust_build() {
        let base = std::env::temp_dir().join(format!("car-adv-installed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let app = base.join("app");
        std::fs::create_dir_all(&app).unwrap();
        assert!(!installed(&app));
        std::fs::create_dir_all(base.join("runtime")).unwrap();
        std::fs::write(base.join("runtime").join("python.exe"), "").unwrap();
        assert!(!installed(&app));
        // The registry's own rule keeps the reference's meaning for a caller that says there is one.
        assert!(
            crate::registry::on_an_installation(true)
                .iter()
                .any(|definition| definition.id == "python_choice")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    /// P7 Q1 (a) and DECISIONS.md "The product's words say what is true of the Rust build (maintainer, 2026-12-05)": on a
    /// Rust installation, whose `runtime\python.exe` and `pythonw.exe` are car-legacy's stand-ins, the registry the
    /// runtime and the hook run - and so the listing the Advanced page draws (`registry::shown`) - has no
    /// python_choice. Its definition stays (`installed_only`).
    #[test]
    fn a_rust_installation_lists_no_python_choice() {
        let base =
            std::env::temp_dir().join(format!("car-adv-no-python-choice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let app = base.join("app");
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(base.join("runtime")).unwrap();
        for stand_in in ["python.exe", "pythonw.exe"] {
            std::fs::write(base.join("runtime").join(stand_in), "car-legacy").unwrap();
        }
        let env = |name: &str| match name {
            "USERPROFILE" | "HOME" => Some(base.to_string_lossy().into_owned()),
            _ => None,
        };
        let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
        let paths = Paths::new(Some(&base.to_string_lossy()), "", &env, os).expect("paths");
        let made = options(&paths, &app);
        let listed: Vec<String> = crate::registry::shown(&made.registry)
            .into_iter()
            .map(|definition| definition.id.clone())
            .collect();
        assert!(listed.iter().any(|id| id == "crash_restart"), "{listed:?}");
        assert!(!listed.iter().any(|id| id == "python_choice"), "{listed:?}");
        let hooked = crate::registry::shipped(installed(&app)).expect("registry");
        assert!(
            !hooked
                .iter()
                .any(|definition| definition.id == "python_choice")
        );
        assert!(
            crate::registry::installed_only()
                .iter()
                .any(|definition| definition.id == "python_choice")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_products_runtime_holds_reset_credit_at_its_beta_statement_revision() {
        // Seat rcnow ("다시 확인받기", 2026-12-04): the runtime the watcher, the Dashboard and the Stop hook take reads a
        // stored reset_credit row against revision 2, as the statement the person says yes to names it.
        let base =
            std::env::temp_dir().join(format!("car-adv-rcnow-revision-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let env = |name: &str| match name {
            "USERPROFILE" | "HOME" => Some(base.to_string_lossy().into_owned()),
            _ => None,
        };
        let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
        let paths = Paths::new(Some(&base.to_string_lossy()), "", &env, os).expect("paths");
        let made = options(&paths, &base);
        assert_eq!(
            made.registry.get("reset_credit").map(|each| each.revision),
            Some(2)
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_make_that_raises_is_let_out_with_its_own_class() {
        let base = std::env::temp_dir().join(format!("car-adv-make-raised-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let env = |name: &str| match name {
            "USERPROFILE" | "HOME" => Some(base.to_string_lossy().into_owned()),
            _ => None,
        };
        let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
        let paths = Paths::new(Some(&base.to_string_lossy()), "", &env, os).expect("paths");
        let mut made = options(&paths, &base);
        made.policy = Arc::new(|| Ok(crate::policy::Policy::default()));
        made.auto_check = None;
        made.log = None;
        made.maker = Arc::new(|definition: &crate::registry::CapabilityDef, _: &Paths| {
            if definition.id == "keep_going" {
                crate::runtime::make_raised(crate::capabilities::Raised::new("ValueError"));
            }
            None
        });
        let shared = crate::runtime::Shared::new(paths, made);
        let (raised, plain) =
            shared.enter(|runtime| (runtime.make("keep_going"), runtime.make("headless_run")));
        assert_eq!(
            raised.err().map(|raised| raised.class),
            Some("ValueError".to_owned())
        );
        assert_eq!(
            plain.err().map(|raised| raised.class),
            Some("TypeError".to_owned())
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn multi_sz_stops_at_the_first_empty_string() {
        assert_eq!(multi_sz(&[]), Vec::<String>::new());
        assert_eq!(
            multi_sz(&[b'x', 0, 0, 0, b'y', 0]),
            vec!["x".to_owned(), "y".to_owned()]
        );
        assert_eq!(
            multi_sz(&[b'x', 0, 0, 0, 0, 0, b'y', 0]),
            vec!["x".to_owned()]
        );
        assert_eq!(multi_sz(&[b'x', 0, b'y', 0]), vec!["xy".to_owned()]);
    }
}

#[cfg(test)]
mod languages_tests {
    fn korean_first() -> Vec<String> {
        vec!["ko-KR".to_owned(), "en-US".to_owned()]
    }

    #[test]
    fn the_cards_and_the_catalogs_read_the_installed_windows_languages() {
        super::install_windows_languages(korean_first);
        assert_eq!(super::windows_languages(), korean_first());
        let none = |_: &str| None;
        assert_eq!(
            car_words::l10n::current(&none, &super::windows_languages),
            "ko"
        );
        let base = std::env::temp_dir().join(format!("car-adv-languages-{}", std::process::id()));
        let env = |name: &str| match name {
            "USERPROFILE" | "HOME" => Some(base.to_string_lossy().into_owned()),
            _ => None,
        };
        let os = car_config::Os::here(false, std::sync::Arc::new(car_control::host::Probe));
        let paths = super::Paths::new(Some(&base.to_string_lossy()), "", &env, os).expect("paths");
        let world = super::surfaces::world(&paths, &base);
        assert_eq!((world.windows_languages)(), korean_first());
    }
}

#[cfg(test)]
#[path = "source_tree_tests.rs"]
mod source_tree_tests;
