//! Shared SoftDialog questions, refusals and watcher starts.
use crate::{
    bridge::{Answer, Call, Mode},
    data::Data,
    display::{object, text},
    hero::word,
    page::{Ask, Effect, Key, Message, ResultOf, Work},
};
use car_surface::wire::Reply;
use car_ui::{
    controls::button::Weight,
    dialog::{self, Dialog, Prompt},
};

impl ResultOf {
    /// Why an install that has no window of its own did not begin.
    pub fn not_opened(&self, locale: &str) -> String {
        match self {
            Self::Unsaved(page) => word(locale, "installer.done.unsaved").replace(
                "{page}",
                &car_words::l10n::embedded(&car_machine::json::Value::from(page.as_str()), locale),
            ),
            _ => word(locale, "installer.done.not_started"),
        }
    }
}

#[cfg(test)]
pub(crate) fn body(effect: Effect) -> String {
    use car_platform::ui::{
        Drawing,
        text::{Reading, Typesetter},
    };
    use car_ui::{
        paint::Skin,
        theme::{Appearance, Design, Theme},
        tree::Room,
    };
    let Effect::Ask(_, Ask::Dialog(build)) = effect else {
        panic!("missing report")
    };
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let room = Room {
        width: 1100,
        height: 750,
        scale: 1.,
        flow: Default::default(),
    };
    let d = build(&setter, crate::page::measure(&setter, room), room, &skin).unwrap();
    d.tree.widget(d.body).unwrap().said().name.to_string()
}
pub fn say(locale: &str, key: Key, body: String, affirm: Option<&str>) -> Effect {
    question(locale, key, body, affirm, false)
}

/// Dashboard.Dialog with its own dismissal makes that the primary button.
pub fn careful(locale: &str, key: Key, body: String, affirm: &str) -> Effect {
    question(locale, key, body, Some(affirm), true)
}

fn question(locale: &str, key: Key, body: String, affirm: Option<&str>, careful: bool) -> Effect {
    Effect::Ask(
        key,
        buttons(locale, body, affirm, careful, word(locale, "action.cancel")),
    )
}

pub(crate) fn close_question(locale: &str, page: &str) -> Ask {
    let body = word(locale, "dashboard.close.unsaved").replace(
        "{page}",
        &car_words::l10n::embedded(&car_machine::json::Value::from(page), locale),
    );
    buttons(
        locale,
        body,
        Some(&word(locale, "dashboard.close.discard")),
        true,
        word(locale, "dashboard.close.keep"),
    )
}
fn buttons(locale: &str, body: String, affirm: Option<&str>, careful: bool, cancel: String) -> Ask {
    let close = word(locale, "action.close");
    let accept = affirm.map(str::to_owned);
    Ask::Dialog(Box::new(move |setter, m, room, skin| {
        let answer = match &accept {
            None => dialog::Answer::Notice,
            Some(accept) => dialog::Answer::Question {
                accept,
                cancel: if !careful && accept.eq_ignore_ascii_case(&cancel) {
                    &close
                } else {
                    &cancel
                },
                weight: if careful {
                    Weight::Plain
                } else {
                    Weight::Primary
                },
                start_on_cancel: false,
            },
        };
        Dialog::build(
            Prompt {
                title: car_brand::names::NAME,
                close: &close,
                body: &body,
                answer,
            },
            setter,
            m,
            room.flow,
            skin,
        )
    }))
}
fn failure_word(locale: &str, a: &Answer) -> String {
    if matches!(a, Err(crate::bridge::Error::NoAnswer))
        && let Some(key) =
            Some(car_brand::product_text!(no_answer_word, "")).filter(|s| !s.is_empty())
    {
        return word(locale, key);
    }
    word(locale, "action.failed")
}

pub fn report(locale: &str, a: &Answer, out: &mut Vec<Effect>) {
    if matches!(a, Ok(Reply::Ok(_))) {
        return;
    }
    let mut lead = failure_word(locale, a);
    if let Ok(Reply::Refused(r)) = a {
        let code = r.error_code.as_str().unwrap_or_default();
        let said = word(locale, &format!("error.{code}"));
        if code != "request_failed" && !said.is_empty() {
            lead = said
        } else if let Some(english) = r.error.as_str().filter(|s| !s.is_empty()) {
            lead.push_str("\r\n\r\n");
            lead.push_str(english)
        }
    }
    out.push(say(locale, "report", lead, None))
}
/// As [`report`], over the dialog it was asked from, which stays as it is.
pub fn report_over(locale: &str, a: &Answer, out: &mut Vec<Effect>) {
    let mut said = vec![];
    report(locale, a, &mut said);
    out.extend(said.into_iter().map(over));
}
/// The same question over the dialog its page has open.
pub fn over(asked: Effect) -> Effect {
    match asked {
        Effect::Ask(key, ask) => Effect::Over(key, ask),
        other => other,
    }
}
/// The caller routes both the press and the reply here (also Diagnostics).
pub fn watcher(locale: &str, m: &Message, data: &Data, out: &mut Vec<Effect>) {
    match m {
        Message::Press("start") if data.busy.start() => {
            out.push(Effect::Starting);
            out.push(Effect::Call(
                "start",
                Call {
                    mode: Mode::Once,
                    ..Call::read("start-watcher")
                },
                Work::Read,
            ))
        }
        Message::Reply("start", Ok(Reply::Ok(map))) => {
            let detail = match object(map, "result").and_then(|m| text(m, "state")) {
                Some("running" | "already-running") => None,
                Some("exited") => Some("start.exited"),
                _ => Some("start.unconfirmed"),
            };
            out.push(Effect::Started(detail))
        }
        Message::Reply("start", a) => {
            out.push(Effect::Started(None));
            let mut body = word(locale, "start.failed");
            if let Ok(Reply::Refused(r)) = a
                && let Some(s) = r.error.as_str()
            {
                body.push_str("\r\n\r\n");
                body.push_str(s)
            }
            out.push(say(locale, "failed", body, None))
        }
        _ => {}
    }
}

#[test]
fn closeask_layout() {
    use car_platform::ui::{
        Drawing, Pixels,
        frame::Bounds,
        text::{Reading, Typesetter},
    };
    use car_ui::{
        layout::Flow,
        paint::Skin,
        theme::{Appearance, Design, TextSize, Theme},
        tree::Room,
    };
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    for &locale in car_words::l10n::LOCALES {
        let flow = Flow::of(locale);
        let setter = Typesetter::new(
            &drawing,
            locale,
            if flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        for dpi in [1f32, 1.5, 2.25] {
            for size in [1., 2.25] {
                let text = TextSize::new(size);
                let _fonts = text.dashboard();
                let scale = dpi * text.factor();
                let room = Room {
                    width: (1000. * scale) as i32,
                    height: (618. * scale) as i32,
                    scale,
                    flow,
                };
                let m = crate::page::measure(&setter, room);
                for key in ["nav.settings", "diag.tools", "nav.pending", "nav.history"] {
                    let page = word(locale, key);
                    let Ask::Dialog(make) = close_question(locale, &page) else {
                        panic!()
                    };
                    let mut d = make(&setter, m, room, &skin).unwrap();
                    d.fit(&setter, m, Pixels::new(0, 0, room.width, room.height))
                        .unwrap();
                    let body = d.tree.widget(d.body).unwrap().said().name.to_string();
                    assert!(
                        !page.is_empty() && body.contains(&page),
                        "{locale} {key} {body}"
                    );
                    assert_eq!(d.default, d.cancel);
                    let card = d.tree.pixels(d.card);
                    for id in [d.accept.unwrap(), d.cancel.unwrap()] {
                        let at = d.tree.pixels(id);
                        assert!(
                            at.x >= card.x
                                && at.right() <= card.right()
                                && at.bottom() <= card.bottom(),
                            "{locale} {at:?} {card:?}"
                        );
                    }
                    let issues = car_ui::audit::audit("close", &d.tree, &skin, m, flow);
                    assert!(issues.is_empty(), "{locale} {scale} {issues:?}");
                }
            }
        }
    }
}

#[test]
fn card_boundary_prompt_keeps_refusals_and_start_errors() {
    use crate::bridge::Error;
    let refusal = Ok(Reply::Refused(car_surface::wire::Refusal {
        error: "no".into(),
        error_code: "request_failed".into(),
    }));
    for failure in [refusal, Err(Error::Start), Err(Error::Lost)] {
        assert_eq!(failure_word("en", &failure), word("en", "action.failed"));
    }
    let expected = Some(car_brand::product_text!(no_answer_word, ""))
        .filter(|s| !s.is_empty())
        .unwrap_or("action.failed");
    assert_eq!(
        failure_word("en", &Err(Error::NoAnswer)),
        word("en", expected)
    );
}
