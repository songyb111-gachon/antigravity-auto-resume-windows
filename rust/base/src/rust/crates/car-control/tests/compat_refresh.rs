//! Seat compatfix: the bridge's `compat-refresh` on the product's host (`SystemHost`) is `compatio.run_refresh(home)` -
//! this installation's own `scripts\bootstrap.ps1 -Compatibility`, its one `compatibility:` line read back - where it
//! answered `NotImplementedError` before, so the Diagnostics page's refresh never reached the bootstrap on a Rust
//! installation. And where car-platform's network guard is set, the bootstrap (what reaches the network) is not started.
//!
//! One test in its own binary: it sets the guard's variable, which no other test of this process may see half-set.

use std::path::{Path, PathBuf};

use car_control::host::{Host, SystemHost};
use car_machine::json::Value;

fn scratch() -> PathBuf {
    let base = std::env::temp_dir().join(format!(
        "car-compatfix-refresh-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|each| each.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(base.join("app").join("scripts")).expect("a scratch project root");
    base
}

fn answer_of(reply: &Value) -> (Option<Value>, Option<Value>) {
    match reply {
        Value::Object(map) => (map.get("answer").cloned(), map.get("sequence").cloned()),
        _ => (None, None),
    }
}

#[test]
fn the_refresh_runs_the_installations_bootstrap_unless_the_network_is_guarded() {
    let base = scratch();
    let root = base.join("app");
    let home = base.join("home");
    let marker = base.join("ran.txt");
    // A bootstrap that says it refreshed sequence 9 (exit 0, as REFRESH_EXIT pairs it) and leaves a mark, and the home
    // it was given: nothing here reaches the network.
    let script = format!(
        "param([switch]$Compatibility)\r\nSet-Content -LiteralPath '{}' -Value $env:{}\r\n\
         if (-not $Compatibility) {{ exit 12 }}\r\nWrite-Host 'compatibility: refreshed 9'\r\nexit 0\r\n",
        marker.display(),
        car_config::names::ENV_PLUGIN_HOME
    );
    std::fs::write(root.join("scripts").join("bootstrap.ps1"), script).expect("the stand-in");
    let host = SystemHost::new(&root.to_string_lossy());

    // SAFETY: this binary's only test; nothing else reads the environment meanwhile.
    unsafe { std::env::remove_var(car_brand::names::ENV_CAR_NO_REAL_NETWORK) };
    let reply = host
        .compat_refresh(&home)
        .expect("an answer, not an exception");
    assert_eq!(
        answer_of(&reply),
        (Some(Value::from("refreshed")), Some(Value::from(9_i64))),
        "{reply:?}"
    );
    let said = std::fs::read_to_string(&marker).expect("the bootstrap ran");
    assert_eq!(said.trim(), home.to_string_lossy(), "it was told the home");

    std::fs::remove_file(&marker).expect("the mark goes");
    let record = base.join("network.txt");
    // SAFETY: as above.
    unsafe { std::env::set_var(car_brand::names::ENV_CAR_NO_REAL_NETWORK, &record) };
    let reply = host
        .compat_refresh(&home)
        .expect("an answer, not an exception");
    unsafe { std::env::remove_var(car_brand::names::ENV_CAR_NO_REAL_NETWORK) };
    assert_eq!(
        answer_of(&reply),
        (Some(Value::from("unavailable")), Some(Value::Null)),
        "{reply:?}"
    );
    assert!(
        !Path::new(&marker).exists(),
        "no PowerShell was started under the guard"
    );
    let recorded = std::fs::read_to_string(&record).expect("the refusal is recorded");
    assert_eq!(recorded, "network\tpowershell.exe -Compatibility\n");
    let _ = std::fs::remove_dir_all(&base);
}
