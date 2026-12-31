//! Fresh and shared measurements for the catalog samples in test_wrap_measure_cache.
use super::*;

#[test]
fn wrapped_answers_match_fresh_layouts_in_both_directions() {
    let drawing = Drawing::new().unwrap();
    let style = Style {
        size: 12.,
        weight: Weight::Regular,
    };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../car-words/locales");
    for locale in ["en", "ja", "zh-CN", "ko"] {
        let json = std::fs::read(dir.join(format!("{locale}.json"))).unwrap();
        let catalog: serde_json::Value = serde_json::from_slice(&json).unwrap();
        let mut samples: Vec<_> = catalog.as_object().unwrap().values()
            .filter_map(|v| v.as_str())
            .filter(|s| !s.trim().is_empty() && !s.chars().any(|c| matches!(c as u32,
                0xac00..=0xd7af | 0x1100..=0x11ff | 0x3130..=0x318f | 0xa960..=0xa97f | 0xd7b0..=0xd7ff)))
            .collect();
        samples.sort_by_key(|s| (s.chars().count(), *s));
        samples.dedup();
        if samples.len() > 14 {
            samples.drain(4..samples.len() - 10);
        }
        assert!(samples.len() >= if locale == "ko" { 5 } else { 10 });
        for reading in [Reading::LeftToRight, Reading::RightToLeft] {
            let setter = Typesetter::new(&drawing, locale, reading);
            for text in &samples {
                for room in [0., 1., 180., 420., 100000.] {
                    let base = Setting::words(style, room);
                    for setting in [
                        base,
                        Setting {
                            align: Align::Centre,
                            ..base
                        },
                        Setting {
                            fit: Fit::Ellipsis,
                            ..base
                        },
                        Setting {
                            style: Style { size: 14., ..style },
                            ..base
                        },
                        Setting {
                            room: (room - 8.).max(0.),
                            ..base
                        },
                    ] {
                        let shared = setter.paragraph(text, &setting).unwrap();
                        let again = setter.paragraph(text, &setting).unwrap();
                        assert!(Rc::ptr_eq(&shared, &again));
                        assert_eq!(again.setting(), &setting);
                        let fresh = setter.lay_out(text, &setting).unwrap();
                        assert_eq!(again.extent(), fresh.extent());
                        assert_eq!(again.lines(), fresh.lines());
                        assert!(setter.kept() <= KEPT);
                    }
                }
            }
        }
    }
}
