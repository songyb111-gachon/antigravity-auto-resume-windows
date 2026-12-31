//! Round trips through the settings used by this build.
use car_machine::json::{Map, Value, from_str};
use car_policy::settings::{self, Settings, products};
use std::path::Path;

struct Files;

impl settings::os::Os for Files {
    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
    fn is_junction(&self, _: &Path) -> bool {
        false
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        Ok(text.to_vec())
    }
}

#[test]
fn one_hidden_start_key_after_read_edit_and_save() {
    let name = products::THIS.start;
    for spelling in [name, products::CODEX.start] {
        let raw = Value::Object(Map::from([(spelling.into(), Value::Bool(true))]));
        let values = Settings::read(&Files, &Value::Object(settings::migrate(&raw)));
        assert_eq!(values.start_with_codex().typed(), Some(&true));
        let map = values.into_map();
        assert_eq!(map.get(name), Some(&Value::Bool(true)));
        assert_eq!(map.len(), settings::defaults().len());
        assert_eq!(
            settings::validate_update(&Files, &raw).unwrap().get(name),
            map.get(name)
        );
    }
    let file = std::env::temp_dir().join(format!("hidden-start-{}.json", std::process::id()));
    let legacy = from_str(r#"{"start_with_codex":true}"#).unwrap();
    settings::save(&Files, &file, &legacy).unwrap();
    let read_back = settings::read(&Files, &file).unwrap();
    let stored = std::fs::read_to_string(&file).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(read_back.get(name), Some(&Value::Bool(true)));
    assert_eq!(stored.matches("start_with_").count(), 1);
    let both = from_str(r#"{"start_with_codex":true,"start_with_app":false}"#).unwrap();
    let expected = name == products::CODEX.start;
    assert_eq!(settings::coerce(&Files, &both)[name], Value::Bool(expected));
}

#[test]
fn an_edit_keeps_historical_values_off_the_live_map() {
    if products::THIS.executable.is_some()
        || products::THIS.recovery.contains(&"network_transient")
        || products::THIS.recovery.contains(&"stream_interrupted")
    {
        return;
    }
    let root = std::env::temp_dir().join(format!("kept-fields-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let path = root.join("settings.json");
    let old = r#"{"config_version":1,"codex_exe":"old.exe","recover_network_transient":true,
        "custom_message_network_transient":"keep me","recover_stream_interrupted":false,
        "custom_message_stream_interrupted":"keep me too","unrecognized":true}"#;
    std::fs::write(&path, old).unwrap();
    let bytes = settings::file_bytes(&settings::defaults()).unwrap();
    let too_large = settings::save_within(
        &Files,
        &path,
        &Value::Object(settings::defaults()),
        bytes.len() as u64,
    );
    assert!(matches!(
        too_large,
        Err(settings::SettingsError::Refused(_))
    ));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
    let changes = from_str(r#"{"observe_only":true}"#).unwrap();
    let saved = settings::update(&Files, &path, &changes).unwrap();
    let live = settings::read(&Files, &path).unwrap();
    let Value::Object(file) = &from_str(&std::fs::read_to_string(&path).unwrap()).unwrap() else {
        panic!()
    };
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(file["observe_only"], Value::Bool(true));
    assert!(!file.contains_key("unrecognized"));
    let Value::Object(original) = &from_str(old).unwrap() else {
        panic!()
    };
    for name in [
        "codex_exe",
        "recover_network_transient",
        "recover_stream_interrupted",
        "custom_message_network_transient",
        "custom_message_stream_interrupted",
    ] {
        assert_eq!(file.get(name), original.get(name), "{name}");
        assert!(!live.contains_key(name) && !saved.contains_key(name));
    }
}
