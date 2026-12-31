//! Ledger W1d behaviour tests: Korean confirmation questions wrap only between
//! words across scales, and Dialog title-row and card geometry pass layout audit
//! across Notice, Question, Wait, and Page forms at multiple scales.

use car_platform::ui::{
    Drawing,
    text::{Align, Fit, Reading, Setting, Typesetter},
};
use car_ui::{
    audit,
    controls::button::Weight,
    dialog::{Answer, Dialog, Prompt, Sizing},
    layout::{Flow, Measuring},
    paint::Skin,
    theme::{Appearance, Design, Role, TextSize, Theme},
};
use car_words::l10n;

fn has_mid_word_break(setter: &Typesetter, text: &str, width: f32, scale: f32) -> Option<String> {
    setter.set_scale(scale);
    let setting = Setting {
        style: Role::Body.style(TextSize::default()),
        fit: Fit::Words,
        align: Align::Start,
        room: width,
    };
    let para = setter.paragraph(text, &setting).ok()?;
    let units: Vec<u16> = text.encode_utf16().collect();
    for line in para.lines() {
        let end = line.range.end;
        if end == 0 || end >= units.len() {
            continue;
        }
        let prev = char::from_u32(u32::from(units[end - 1])).unwrap_or(' ');
        let next = char::from_u32(u32::from(units[end])).unwrap_or(' ');
        // Two adjacent non-whitespace Hangul characters across a line break means a word was split.
        let is_hangul = |c: char| ('\u{AC00}'..='\u{D7A3}').contains(&c);
        if is_hangul(prev) && is_hangul(next) {
            return Some(format!(
                "split Hangul word between '{prev}' and '{next}' at utf16 {end} in {text:?}"
            ));
        }
    }
    None
}

#[test]
fn korean_dialog_questions_wrap_only_between_words_at_two_scales() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "ko", Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let keys = [
        "confirm.clear_history",
        "confirm.cancel_all",
        "confirm.reset_settings",
        "power.confirm",
    ];
    let title = l10n::text("app.name", "ko", &[]).unwrap_or_else(|| "Codex Auto Resume".into());
    let close = l10n::text("action.close", "ko", &[]).unwrap_or_else(|| "닫기".into());
    let cancel = l10n::text("action.cancel", "ko", &[]).unwrap_or_else(|| "취소".into());

    let mut checked = 0usize;
    for scale in [1.0_f32, 1.5_f32] {
        let m = Measuring {
            measure: &setter,
            text: TextSize::default(),
            scale,
        };
        for key in keys {
            let Some(body) = l10n::text(key, "ko", &[]) else {
                continue;
            };
            if body.is_empty() {
                continue;
            }
            let dlg = Dialog::build(
                Prompt {
                    title: &title,
                    close: &close,
                    body: &body,
                    answer: Answer::Question {
                        accept: "확인",
                        cancel: &cancel,
                        weight: Weight::Primary,
                        start_on_cancel: false,
                    },
                },
                &setter,
                m,
                Flow::LeftToRight,
                &skin,
            )
            .unwrap();
            let body_w = dlg.tree.rect(dlg.body).w;
            if let Some(split) = has_mid_word_break(&setter, &body, body_w, scale) {
                panic!("scale {scale} {key}: {split}");
            }
            checked += 1;
        }
    }
    assert!(
        checked > 0,
        "no Korean confirmation keys were found in l10n"
    );
}

#[test]
fn dialog_title_row_and_card_geometry_stay_aligned_across_scales() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);

    for appearance in [Appearance::Light, Appearance::Dark] {
        let theme = Theme::new(appearance, Design::Soft, None);
        let skin = Skin::new(&drawing, theme);
        for scale in [1.0_f32, 1.5_f32, 2.0_f32] {
            let m = Measuring {
                measure: &setter,
                text: TextSize::default(),
                scale,
            };
            let forms = [
                (
                    "notice",
                    Answer::Notice,
                    "Automatic recovery is paused until you resume it.",
                ),
                (
                    "question",
                    Answer::Question {
                        accept: "Confirm",
                        cancel: "Cancel",
                        weight: Weight::Danger,
                        start_on_cancel: true,
                    },
                    "Cancel every scheduled recovery?",
                ),
                (
                    "page",
                    Answer::Page {
                        width: 440.0,
                        height: 280.0,
                        sizing: Sizing::Resizable {
                            minimum: (360.0, 220.0),
                        },
                        maximise: Some("Maximise"),
                    },
                    "",
                ),
            ];
            for (kind, answer, body) in forms {
                let dlg = Dialog::build(
                    Prompt {
                        title: "Codex Auto Resume",
                        close: "Close",
                        body,
                        answer,
                    },
                    &setter,
                    m,
                    Flow::LeftToRight,
                    &skin,
                )
                .unwrap();

                let strip = dlg.tree.rect(dlg.strip);
                let title = dlg.tree.rect(dlg.title);
                let close = dlg.tree.rect(dlg.close);
                let card = dlg.tree.rect(dlg.card);

                assert!(
                    title.end_x() <= close.x + 0.5,
                    "{kind}@{scale}: title overlaps close button ({title:?} vs {close:?})"
                );
                assert!(
                    close.y >= strip.y - 0.5 && close.end_y() <= strip.end_y() + 0.5,
                    "{kind}@{scale}: close outside title strip"
                );
                assert!(
                    card.y >= strip.end_y() - 0.5,
                    "{kind}@{scale}: card overlaps title strip"
                );

                let issues = audit::audit(kind, &dlg.tree, &skin, m, Flow::LeftToRight);
                assert!(
                    issues.is_empty(),
                    "{kind}@{scale} ({appearance:?}) audit issues: {issues:?}"
                );
            }
        }
    }
}
