//! Where a run of `agy` is opened, refused and left behind as `cli_backend.py` does it.
use super::crash::{exit, worker};
use super::locks_and_activity::open_cli;
use super::mends::DualClock;
use super::model_and_hours::write_cli_talk;
use super::process_handle::assert_no_byte_written;
use super::*;

fn cli_home(root: &Path) -> PathBuf {
    root.join(".gemini/antigravity-cli")
}
/// Another conversation of `agy`'s that stopped at `at` and says it comes back at `reset`.
fn other_stop(a: &App, number: u32, at: f64, error: app::Error) -> Talk {
    let root = &a.scene.root;
    let mut talk = Talk::new(number, &[(at, Some(error))]);
    talk.over = json!({"app_data_dir":"antigravity-cli","workspace_uris":root.join("work 한글")});
    write_cli_talk(a, &cli_home(root), &talk);
    talk
}
fn refusal(cli: &Cli) -> String {
    let fault = try_prepare(cli, marker()).unwrap().err().unwrap();
    fault.reason.as_str().to_owned()
}
fn settings_files(root: &Path) -> Vec<String> {
    let all = fs::read_dir(root.join("product")).unwrap().flatten();
    all.map(|e| e.file_name().into_string().unwrap())
        .filter(|name| name.ends_with(".json"))
        .collect()
}

#[test]
fn the_child_gets_the_persons_environment() {
    let a = setup("normal", false);
    let root = &a.scene.root;
    fs::write(root.join("wants-env"), []).unwrap();
    assert_eq!(exit(&mut worker(root, "ask")), 41);
    assert_eq!(exit(&mut worker(root, "proof")), 44);
    assert!(root.join("received").exists());
}
