//! The real bridge calls our Compatibility implementation. The only executable
//! involved is a scratch bootstrap that cannot reach the network.
use aar_product::Antigravity;
use car_control::{Control, bridge, host::SystemHost};
use car_policy::plug::Guarded;
use std::{fs, path::Path, sync::Arc};

#[test]
fn compatibility_refresh_uses_the_product_and_respects_the_network_guard() {
    let scratch = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/scratch")
        .join(format!("card-refresh-{}", std::process::id()));
    let app = scratch.join("app");
    let home = scratch.join("home");
    let desktop = scratch.join("desktop");
    fs::create_dir_all(app.join("scripts")).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&desktop).unwrap();
    let marker = scratch.join("called");
    fs::write(
        app.join("scripts/bootstrap.ps1"),
        format!(
            "param([switch]$Compatibility)\n\
             if (-not $Compatibility) {{ exit 1 }}\n\
             [IO.File]::WriteAllText('{}', 'called')\n\
             Write-Host 'compatibility: refreshed 9'\nexit 0\n",
            marker.display()
        ),
    )
    .unwrap();
    let root = app.to_str().unwrap();
    let product = Arc::new(Antigravity::keeping_data_in(&desktop).with_rows());
    let host = SystemHost::for_app(root, product);
    let paths = car_watcher::app::paths(Some(home.to_str().unwrap()), root).unwrap();
    let control = Control::new(paths, Arc::new(host), Arc::new(Guarded::null()));
    let ask = || {
        let mut reply = Vec::new();
        let code = bridge::one_shot(
            &control,
            &["compat-refresh".into()],
            &mut &[][..],
            &mut reply,
        );
        let value: serde_json::Value = serde_json::from_slice(&reply).unwrap();
        assert_eq!(code, 0, "{value}");
        value["result"].clone()
    };
    let guard = car_brand::names::ENV_CAR_NO_REAL_NETWORK;
    let record = scratch.join("network");
    // This is the only test in the binary. The first call runs only the
    // scratch script; the second must stop before starting PowerShell.
    unsafe { std::env::remove_var(guard) };
    let reply = ask();
    assert_eq!(reply["answer"], "refreshed");
    assert_eq!(reply["sequence"], 9);
    assert!(marker.is_file());
    fs::remove_file(&marker).unwrap();
    unsafe { std::env::set_var(guard, &record) };
    let reply = ask();
    assert_eq!(reply["answer"], "unavailable");
    assert!(reply["sequence"].is_null());
    assert!(!marker.exists());
    assert_eq!(
        fs::read_to_string(&record).unwrap(),
        "network\tpowershell.exe -Compatibility\n"
    );
    fs::remove_dir_all(scratch).unwrap();
}
