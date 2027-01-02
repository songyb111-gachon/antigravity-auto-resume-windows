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
fn every_language_names_each_pool_once_gemini_first() {
    let mut data = Data::new();
    data.now = 1_800_000_180.;
    let reading = car_machine::json::from_str(
        r#"{
        "read_at":1800000000,
        "windows":[
            {"bucket":"claude_gpt","window":"primary","window_minutes":300,"used_percent":40,"reset_at":null},
            {"bucket":"claude_gpt","window":"secondary","window_minutes":10080,"used_percent":40,"reset_at":null},
            {"bucket":"gemini","window":"primary","window_minutes":300,"used_percent":99.999999,"reset_at":null},
            {"bucket":"gemini","window":"secondary","window_minutes":10080,"used_percent":40,"reset_at":null}
        ]
    }"#,
    )
    .unwrap()
    .into_object()
    .unwrap();
    for locale in car_words::l10n::LOCALES {
        let w = Words {
            locale,
            data: &data,
        };
        let line = w.usage(&reading).expect(locale);
        let gemini = format!("{}: ", w.s("usage.pool.gemini"));
        let third = format!("{}: ", w.s("usage.pool.claude_gpt"));
        assert_eq!(line.matches(&gemini).count(), 1, "{locale}: {line}");
        assert_eq!(line.matches(&third).count(), 1, "{locale}: {line}");
        assert!(
            line.find(&gemini).unwrap() < line.find(&third).unwrap(),
            "{locale}: {line}"
        );
        if *locale == "en" {
            assert!(line.contains("5-hour 1% left"), "{line}");
        }
    }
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

#[test]
fn each_tray_bar_identifies_its_pool_but_the_tip_groups_them() {
    let snapshot = car_machine::json::from_str(
        r#"{"advanced":{"meter":{"windows":[
        {"bucket":"claude_gpt","window_minutes":300,"used_percent":0},
        {"bucket":"gemini","window_minutes":300,"used_percent":99.9},
        {"bucket":"gemini","window_minutes":10080,"used_percent":100},
        {"bucket":"claude_gpt","window_minutes":10080,"used_percent":60}
    ]}}}"#,
    )
    .unwrap();
    let mut strings = car_machine::json::Map::new();
    for (k, v) in car_words::l10n::catalog("en") {
        strings.insert(k.as_str().into(), v.as_str().into());
    }
    let parts = car_tray::words::parts(
        &snapshot,
        &car_machine::json::Value::Object(strings),
        0.,
        "standard",
    );
    assert_eq!(parts.meter.len(), 4);
    for (bar, label) in parts.meter.iter().zip([
        "Gemini: 5-hour",
        "Gemini: weekly",
        "Claude and GPT: 5-hour",
        "Claude and GPT: weekly",
    ]) {
        assert_eq!(bar.label, label);
    }
    assert!(parts.meter[0].low && parts.meter[1].low);
    assert_eq!(parts.joined().matches("Gemini:").count(), 1);
    assert_eq!(parts.joined().matches("Claude and GPT:").count(), 1);
}

#[test]
fn dashboard_words_are_available_in_the_window_model() {
    use car_config::product_text;
    let data = Data::new();
    assert_eq!(product_text!(local_card, ""), "yes");
    assert_eq!(product_text!(own_report, ""), "yes");
    assert_eq!(product_text!(pick_notes, ""), "advanced_since");
    assert!(car_config::names::own_report());
    const { assert!(!car_config::names::IS_CODEX) };
    let prefix = product_text!(rescan_reason, "");
    for locale in car_words::l10n::LOCALES {
        let w = Words {
            locale,
            data: &data,
        };
        assert_eq!(
            w.s(product_text!(no_answer_word, "")),
            w.s("action.no_answer")
        );
        assert_ne!(w.s("action.no_answer"), w.s("action.failed"));
        assert!(
            w.field(product_text!(updated_from_word, ""), "version", "0.1.4")
                .contains("0.1.4")
        );
        assert!(!w.s("action.own_report").is_empty());
        for reason in [
            "duplicate_marker",
            "home_unknown",
            "later_user_unproven",
            "latest_turn_changed",
            "message_not_projected",
            "out_of_time",
            "projection_stale",
            "stop_step_missing",
            "too_large",
            "transcript_missing",
            "unreadable",
        ] {
            let label = w.s(&format!("{prefix}{reason}"));
            assert!(!label.is_empty(), "{locale} {reason}");
            assert_eq!(label, w.s(&format!("desktop.rescan.reason.{reason}")));
        }
    }
    let mut out = Vec::new();
    car_window::prompts::report("en", &Err(car_window::bridge::Error::NoAnswer), &mut out);
    assert_eq!(out.len(), 1);
}

#[test]
fn the_report_opens_locally_and_the_card_fetches_its_data_once() {
    use car_window::page::{Effect, Message};
    let data = Data::new();
    let mut page = car_window::pages::diagnostics::create();
    let mut out = Vec::new();
    for _ in 0..2 {
        page.receive(Message::Press("diag.compat_refresh"), &data, &mut out);
        assert!(matches!(&out[..], [Effect::Call("compat-refresh", ..)]));
    }
    out.clear();
    page.receive(Message::Press("action.own_report"), &data, &mut out);
    assert!(matches!(&out[..], [Effect::Tool("own-report", _)]));
}

#[test]
fn a_lost_reply_after_rescan_is_never_an_invitation_to_repeat_it() {
    use car_window::bridge::{Answer, Call, Client, Error, Lines, Transport};
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
            mpsc,
        },
        time::Duration,
    };
    struct Pipe {
        lines: Option<Lines>,
        sent: bool,
        failure: Error,
        writes: Arc<AtomicUsize>,
    }
    impl Transport for Pipe {
        fn open(&mut self, lines: Lines) -> Result<(), Error> {
            self.lines = Some(lines);
            Ok(())
        }
        fn write(&mut self, _: String) -> Result<(), Error> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            self.lines.as_ref().unwrap().post(Err(self.failure));
            Ok(())
        }
        fn sent(&self) -> bool {
            self.sent
        }
        fn close(&mut self, _: bool) {}
        fn once(
            &mut self,
            _: Call,
            _: Duration,
            _: Arc<AtomicBool>,
            done: Box<dyn FnOnce(Answer) + Send>,
        ) {
            self.writes.fetch_add(1, Ordering::SeqCst);
            done(Err(Error::Fault));
        }
    }
    for failure in [Error::Lost, Error::Timeout, Error::Unreadable] {
        for sent in [false, true] {
            let writes = Arc::new(AtomicUsize::new(0));
            let pipe = Pipe {
                lines: None,
                sent,
                failure,
                writes: writes.clone(),
            };
            let client = Client::start(pipe).unwrap();
            let (tx, rx) = mpsc::channel();
            client
                .ask(Call::read("rescan"), move |reply| {
                    tx.send(reply.err()).unwrap()
                })
                .unwrap();
            let got = rx.recv_timeout(Duration::from_secs(45)).unwrap();
            assert_eq!(got, Some(if sent { Error::NoAnswer } else { failure }));
            assert_eq!(writes.load(Ordering::SeqCst), 1);
        }
    }
}
