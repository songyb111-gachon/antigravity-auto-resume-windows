//! car-adv-host: the advanced edition's `car_core.dll` (P6-DESIGN 1, the maintainer's Q3: one host exe for both editions,
//! the edition differences in each edition's core DLL).
//!
//! car-host's six exports (`car_host_lib::export_core!`) over the advanced edition's [`Factory`]: the same bodies as
//! the standard DLL, the plug the only difference. car-host's own exports are off here (`default-features = false`), so
//! the two editions' six never meet in one DLL.
//!
//! The plug is `edition.load(paths)` of an advanced installation (car-adv's `product::plug`): NULL where the advanced
//! package is not beside core's in `app\src`, else `plug.py`'s `AdvancedPlug` over the product's options - the shipped
//! registry, Windows' policy keys, the package's catalogs, the product's edges and every capability's `make` with the
//! installation's live world (seat S7.3d). With no capability on, every decision answers as NULL does ("an advanced
//! installation with nothing on is the standard one", held by src/advanced/tests/test_advanced_package.py).
//!
//! [`Factory`]: car_host_lib::abi::Factory

use car_policy::plug::Guarded;

/// The advanced edition's plug for a home, made once per watcher process (`edition.plug(paths)`).
pub fn advanced_plug(paths: &car_adv::product::Paths) -> Guarded {
    advanced_plug_in(paths, &car_adv::product::project_root())
}

/// [`advanced_plug`] for the installation (or source tree) whose `app` is `project_root`.
fn advanced_plug_in(paths: &car_adv::product::Paths, project_root: &std::path::Path) -> Guarded {
    // Windows' preferred UI languages for the plug's cards and catalogs: the reader the standard core reads (portfixb),
    // installed before the plug is made.
    car_adv::product::install_windows_languages(car_platform::languages::preferred_ui_languages);
    car_adv::product::plug_in(paths, project_root)
}

car_host_lib::export_core!(advanced_plug);

#[cfg(test)]
mod tests {
    use super::*;
    use car_policy::plug::Edition;

    fn scratch(name: &str) -> (std::path::PathBuf, car_adv::product::Paths) {
        let base = std::env::temp_dir().join(format!("car-adv-host-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("scratch");
        let home = base.join("home").to_string_lossy().into_owned();
        let paths = car_adv::product::hook::paths_of(&home, &base.join("app")).expect("paths");
        (base, paths)
    }

    /// An `app` with no advanced package beside its `src` is no advanced installation: `edition.load` finds the
    /// standard edition, as an advanced core copied out of its archive would. The test program itself is no such
    /// `app` any more: built in the source tree's cargo workspace, it finds the tree's `src\advanced\src` (seat smallbeh),
    /// so the factory's look is held on a scratch `app` of its own, and the exported factory on the program's own root.
    #[test]
    fn the_factory_is_edition_load() {
        let (base, paths) = scratch("load");
        let app = base.join("app");
        std::fs::create_dir_all(app.join("src")).expect("src");
        assert!(advanced_plug_in(&paths, &app).is_null());
        let package = app.join("src").join(car_adv::product::PACKAGE);
        std::fs::create_dir_all(&package).expect("package");
        std::fs::write(package.join("__init__.py"), "").expect("init");
        let plug = advanced_plug_in(&paths, &app);
        assert_eq!(plug.edition(), Edition::Advanced);
        assert_eq!(plug.badge(), "Advanced");
        assert!(!plug.is_null());
        assert_eq!(plug.held().damaged(), None);
        // The exported factory looks where the program's own root says: NULL exactly where no package is there.
        let root = car_adv::product::project_root();
        let found = car_policy::plug::edition::beside(&car_adv::product::package_src(&root));
        assert_eq!(
            advanced_plug(&paths).is_null(),
            !found,
            "{}",
            root.display()
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_six_answer_before_a_start() {
        assert_eq!(car_stop(), 0);
        let request = br#"{"argv": "run"}"#;
        let mut length = 0usize;
        // SAFETY: `request` lives for the call; `length` is the test's.
        let reply = unsafe { car_start(request.as_ptr(), request.len(), &mut length) };
        // SAFETY: `length` bytes the core handed out.
        let text = unsafe { std::slice::from_raw_parts(reply, length) }.to_vec();
        assert_eq!(text, br#"{"abi": 1, "ok": false, "error": "bad_request"}"#);
        // SAFETY: handed back once with its own length.
        unsafe { car_free(reply, length) };
    }
}
