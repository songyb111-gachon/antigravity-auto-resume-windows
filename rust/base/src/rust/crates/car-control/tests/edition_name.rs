//! Integration 16, item b: SystemHost's `edition_name` is the edition the build runs as - v0.6.26's
//! `edition.name().value`, the advanced package's presence beside core's `src` (car-policy `edition::name`, which car-bin's
//! `edition_running` reads too) - not a constant "standard". Status's plugin copy (`Control::plugin_copy`), setup's Apps
//! entry (car-bin setup.rs `addremove_register(home, edition_name, ...)`; v0.6.26 scripts/plugin_setup.py
//! `addremove.register(home, edition.name().value, ...)`) and the watcher's host (car-watcher's WatcherHost delegates)
//! read it, so the advanced exe would have registered its Apps entry under the standard edition's key.

use car_control::host::{Host, SystemHost};
use car_policy::plug::edition::ADVANCED_PACKAGE;

#[test]
fn the_edition_name_is_the_advanced_packages_presence_beside_src() {
    let base =
        std::env::temp_dir().join(format!("car-control-edition-name-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let app = base.join("app");
    let package = app.join("src").join(ADVANCED_PACKAGE);
    std::fs::create_dir_all(&package).expect("package");
    let name = |root: &std::path::Path| SystemHost::new(&root.to_string_lossy()).edition_name();

    // A folder of that name with no `__init__.py` is a namespace package, which is no edition.
    assert_eq!(name(&app), "standard");
    std::fs::write(package.join("__init__.py"), "").expect("init");
    assert_eq!(name(&app), "advanced");
    assert_eq!(name(&base.join("elsewhere")), "standard");
    let _ = std::fs::remove_dir_all(&base);
}
