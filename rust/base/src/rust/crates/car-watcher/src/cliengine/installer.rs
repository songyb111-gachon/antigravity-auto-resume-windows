//! What the core's `setup-answers` looks at before it claims the home for an installation (v0.6.28-beta.2): the
//! Codex that install.ps1 would register the plugin with, by install.ps1's own rule (Get-CodexCli), and whether it takes
//! plugins. Only a yes or no comes of it: install.ps1 finds the engine again for itself.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use car_codex::pairing::CODEX_APP_NAME;
use car_codex::transport::telemetry_off;
use car_machine::domain::ids::codex_app_family;
use car_platform::appxstatus::package_status_ok;
use car_platform::kernel::{PackageRecord, package_records};
use car_platform::realengine;
use car_platform::spawn::{Spawn, Stream};

/// How long `codex plugin --help` may take: it reads nothing and asks nothing of the network.
const HELP_LIMIT: Duration = Duration::from_secs(60);

/// Get-CodexCli: the newest `codex.exe` the desktop app put under `%LOCALAPPDATA%\OpenAI\Codex\bin`, else the one in the
/// Codex app's own Store package where this process finds OpenAI's signature on it ([`super::official_engine`], offline).
/// None where there is neither - and for this PC's real Codex while the real-engine guard is on.
pub fn engine() -> Option<String> {
    let found = newest_in_bin().or_else(store_engine)?;
    (!realengine::refused(false, &found)).then_some(found)
}

fn newest_in_bin() -> Option<String> {
    let bin = PathBuf::from(std::env::var_os("LOCALAPPDATA").filter(|each| !each.is_empty())?)
        .join(car_config::names::VENDOR)
        .join(car_config::names::APP)
        .join(car_config::names::APP_BIN);
    std::fs::read_dir(bin)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join(car_config::names::APP_EXE))
        .filter(|path| path.is_file())
        .max_by_key(|path| path.metadata().and_then(|data| data.modified()).ok())
        .map(|path| path.to_string_lossy().into_owned())
}

/// Exactly one package of the app's name and family, from the Store, with its engine, signed as the watcher wants it.
fn store_engine() -> Option<String> {
    let package = store_package(package_records(&codex_app_family())?, package_status_ok)?;
    let engine = format!(car_config::product_text!(engine_path), package.root);
    (PathBuf::from(&engine).is_file()
        && !realengine::refused(false, &engine)
        && super::official_engine(&engine).0)
        .then_some(engine)
}

/// install.ps1's Get-CodexCli on the packages of the app's family (which `package_records` was asked for): those with
/// the app's name, a folder, installed from the Store - its `SignatureKind -eq 'Store' -and -not IsDevelopmentMode` - and
/// whose status Windows calls OK (`ok`, its `Status -eq 'Ok'`); exactly one, or none. A package install.ps1 would pass over
/// is passed over here, so the home is never claimed for a Codex the installer then does not find.
fn store_package(
    mut packages: Vec<PackageRecord>,
    ok: impl Fn(&str) -> bool,
) -> Option<PackageRecord> {
    packages.retain(|each| {
        each.from_store()
            && each.name() == CODEX_APP_NAME
            && !each.root.is_empty()
            && ok(&each.full_name)
    });
    if packages.len() == 1 {
        packages.pop()
    } else {
        None
    }
}

/// `codex plugin --help` ended with 0, telemetry off as in every call of ours (STANDARDS C10), no window, nothing read.
pub fn takes_plugins(engine: &str) -> bool {
    let mut argv = telemetry_off(engine);
    argv.extend(["plugin".to_owned(), "--help".to_owned()]);
    let mut env: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| !name.eq_ignore_ascii_case("OTEL_SDK_DISABLED"))
        .collect();
    env.push(("OTEL_SDK_DISABLED".into(), "true".into()));
    let spawn =
        Spawn::new(argv)
            .with_env(env)
            .with_streams(Stream::Null, Stream::Null, Stream::Null);
    car_codex::pairing::start_engine_here(&spawn, cfg!(test))
        .and_then(|child| child.ended_within(HELP_LIMIT))
        .is_ok_and(|code| code == 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_platform::kernel::ORIGIN_STORE;

    fn record(full_name: &str, origin: i32) -> PackageRecord {
        PackageRecord {
            full_name: full_name.to_owned(),
            root: format!("X:\\WindowsApps\\{full_name}"),
            origin,
        }
    }

    /// Review finding 3 (2026-12-21): the core passes over every package install.ps1's Get-CodexCli passes over, its
    /// status included, so `setup-answers` never claims a home for a Codex the installer then does not find. Synthetic
    /// records and a stand-in status: no package of this PC is asked.
    #[test]
    fn a_store_package_is_the_installers_only_where_windows_calls_it_fine() {
        if !car_config::names::IS_CODEX {
            return;
        }
        let app = "OpenAI.Codex_26.1200.1.0_x64__2p2nqsd0c76g0";
        let fine = |name: &str| name == app;
        let chosen =
            store_package(vec![record(app, ORIGIN_STORE)], fine).map(|each| each.full_name);
        assert_eq!(chosen.as_deref(), Some(app));
        // Modified, tampered with, being serviced, waiting for a licence: Status is not Ok.
        assert_eq!(
            store_package(vec![record(app, ORIGIN_STORE)], |_: &str| false),
            None
        );
        // Development mode or sideloaded, another app of the family, no folder: as before.
        assert_eq!(store_package(vec![record(app, 1)], fine), None);
        assert_eq!(
            store_package(
                vec![record("OpenAI.Other_1_x64__2p2nqsd0c76g0", ORIGIN_STORE)],
                |_: &str| true
            ),
            None
        );
        let mut bare = record(app, ORIGIN_STORE);
        bare.root.clear();
        assert_eq!(store_package(vec![bare], fine), None);
        // Two that pass is none, as install.ps1's `$packages.Count -ne 1`; one that passes beside one that does not is it.
        let other = "OpenAI.Codex_26.1100.1.0_x64__2p2nqsd0c76g0";
        assert_eq!(
            store_package(
                vec![record(app, ORIGIN_STORE), record(other, ORIGIN_STORE)],
                |_: &str| true
            ),
            None
        );
        let one = store_package(
            vec![record(other, ORIGIN_STORE), record(app, ORIGIN_STORE)],
            fine,
        );
        assert_eq!(one.map(|each| each.full_name).as_deref(), Some(app));
    }
}
