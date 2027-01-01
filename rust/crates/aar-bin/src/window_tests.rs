//! The Settings model only. No application, data directory or event loop.
use car_window::{data::Data, display::Words};

#[test]
fn window_rescan_explains_desktop_evidence_before_consent() {
    let data = Data::new();
    for locale in [
        "en", "ko", "ja", "zh-CN", "zh-TW", "es", "de", "fr", "pt-BR", "ru", "it", "tr", "pl",
        "uk", "vi", "id", "ar", "he", "fa", "cs", "hu", "th",
    ] {
        let w = Words {
            locale,
            data: &data,
        };
        let desktop = w.s("desktop.rescan.confirm");
        assert!(!desktop.is_empty());
        assert_eq!(w.s("confirm.rescan"), desktop, "{locale}");
    }
}

#[test]
fn window_usage_keeps_the_age_and_both_pools() {
    let mut data = Data::new();
    data.now = 1800000600.;
    let w = Words {
        locale: "en",
        data: &data,
    };
    let reading = car_machine::json::from_str(
        r#"{
        "read_at":1800000000,
        "windows":[
            {"bucket":"claude_gpt","window_minutes":300,"used_percent":0},
            {"bucket":"gemini","window_minutes":300,"used_percent":99.9},
            {"bucket":"gemini","window_minutes":10080,"used_percent":100},
            {"bucket":"claude_gpt","window_minutes":10080,"used_percent":60,"reset_at":1800014400}
        ]
    }"#,
    )
    .unwrap()
    .into_object()
    .unwrap();
    let line = w.usage(&reading).unwrap();
    assert!(line.contains(&w.age(600.)), "{line}");
    assert!(
        line.contains("Gemini: 5-hour 1% left · weekly 0% left"),
        "{line}"
    );
    let time = w.clock_time(1800014400.);
    assert!(!time.is_empty());
    let expected = format!("Claude and GPT: 5-hour 100% left · weekly 40% left, resets {time}");
    assert!(line.ends_with(&expected), "{line}");
    assert!(w.usage(&Default::default()).is_none());
}

#[test]
fn window_resources_contain_every_product_size() {
    let ico = include_bytes!("../../../../assets/antigravity-auto-resume.ico");
    let count = u16::from_le_bytes(ico[4..6].try_into().unwrap());
    assert_eq!(count, 9);
    for name in [
        "AntigravityAutoResume",
        "AntigravityAutoResumeSettings",
        "antigravity-auto-resume-setup",
    ] {
        let resource = std::path::Path::new(env!("OUT_DIR")).join(format!("{name}.res"));
        let bytes = std::fs::read(resource).unwrap();
        for entry in ico[6..].as_chunks::<16>().0.iter().take(usize::from(count)) {
            let length = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            let png = &ico[offset..offset + length];
            assert!(bytes.windows(length).any(|part| part == png), "{name}");
        }
    }
}
