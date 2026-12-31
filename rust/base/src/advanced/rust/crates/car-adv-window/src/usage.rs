use crate::{
    frame::*,
    input,
    keep_on::row_button,
    model::*,
    options::{named, numeric},
    page::Features,
};
use car_machine::json::{Map, Value};
use car_platform::ui::window::{Event, Pointer};
use car_ui::{
    chrome::Spoken,
    clock::{Clock, Motion},
    controls::{
        self, By, Input,
        button::{Button, Weight},
        number::{Bounds, Number},
    },
    dialog::{Answer, Dialog, Outcome, Prompt, Session, Sizing},
    edit::Kind as Edit,
    layout::{Edges, Kind, Place, Style},
    theme::{Role, Token},
    tree::NodeId,
};
use car_window::{
    display::{items, object, text},
    hero::word,
    page::{Ask, Effect, Key, Label, ResultOf, View},
};
const KEYS: [(Key, Key); 2] = [
    ("wrap_custom_five_hour", "save.five"),
    ("wrap_custom_weekly", "save.week"),
];

impl Features {
    pub fn wording(&self, v: &mut View<'_>, p: NodeId) {
        let c = &self.c;
        let option = |k: &str| {
            c.choices()
                .find(|(_, o)| get(o, "key") == k)
                .map(|(_, o)| int(o, "value"))
        };
        if ["window_five_hour", "window_weekly"]
            .iter()
            .all(|k| option(k) == Some(2))
        {
            line(v, p, c.w("option.no_window"), Token::Secondary);
        }
        let Some(m) = c.cards.get("advanced-wordings") else {
            return;
        };
        caption(v, p, c.w("preview.title"));
        for n in ["300", "10080"] {
            if let Some(s) = object(m, "previews").and_then(|a| text(a, n)) {
                line(
                    v,
                    p,
                    format!("{}\r\n{s}", c.w(&format!("preview.{n}"))),
                    Token::Ink,
                );
            }
        }
        if option("wrap_style") != Some(5) {
            return;
        }
        line(v, p, c.w("wording.help"), Token::Secondary);
        for (key, save) in KEYS {
            let label = c.w(&format!("wording.{key}"));
            caption(v, p, label.clone());
            let initial = object(m, "wordings")
                .and_then(|o| text(o, key))
                .unwrap_or_default();
            let e = self.fields.field(
                key,
                &label,
                Edit::Multi,
                int(m, "limit").max(1) as usize,
                initial,
            );
            let id = put(v, p, Style::default().least(0., 72.), e);
            named(v, key, id);
            row_button(v, p, save, &c.w("wording.save"), true, &label);
        }
    }
    pub fn save_words(&mut self, k: Key, out: &mut Vec<Effect>) {
        let Some((key, _)) = KEYS.iter().copied().find(|(_, save)| *save == k) else {
            return;
        };
        let Some(m) = self.c.cards.get("advanced-wordings") else {
            return;
        };
        let value = self
            .fields
            .edits
            .get(key)
            .map(car_ui::edit::TextField::value)
            .or_else(|| object(m, "wordings").and_then(|o| text(o, key)))
            .unwrap_or_default();
        let words = if value.trim().is_empty() {
            Value::Null
        } else {
            value.replace("\r\n", "\n").replace('\n', "\r\n").into()
        };
        let args = fields([
            ("capability", "usage_wrap_up".into()),
            ("key", key.into()),
            ("words", words),
            ("generation", self.c.generation()),
        ]);
        self.act("advanced-wording", args, out);
    }
    pub fn custom_done(&mut self, result: ResultOf, out: &mut Vec<Effect>) {
        let Some(mut custom) = self.custom.take() else {
            return;
        };
        if matches!(result, ResultOf::Dialog(Outcome::Accept, _)) && custom.id == self.c.open {
            if let Some(n) = custom.value() {
                self.act("advanced-option", self.c.option(&custom.key, n), out);
            } else {
                custom.refused = true;
                out.push(custom.ask(&self.c));
                self.custom = Some(custom);
            }
        }
        out.push(Effect::Rebuild);
    }
}

pub struct Custom {
    pub id: String,
    key: String,
    low: i32,
    high: i32,
    numbers: Vec<i64>,
    refused: bool,
    down: Option<NodeId>,
}
impl Custom {
    pub fn new(c: &Catalog, o: &Map) -> Option<Self> {
        let [low, high] = items(o, "custom") else {
            return None;
        };
        let key = get(o, "key");
        let n = int(o, "value");
        let numbers = if key.starts_with("anchor_at_") {
            let minutes = if (2..=1441).contains(&n) {
                i64::from(n - 2)
            } else {
                420
            };
            vec![minutes / 60, minutes % 60]
        } else {
            vec![n.into()]
        };
        Some(Self {
            id: c.open.clone(),
            key: key.into(),
            low: numeric(low)?,
            high: numeric(high)?,
            numbers,
            refused: false,
            down: None,
        })
    }
    fn value(&self) -> Option<i32> {
        match self.numbers.as_slice() {
            [h @ 0..=23, m @ 0..=59] => Some((h * 60 + m + 2) as i32),
            [n] => i32::try_from(*n)
                .ok()
                .filter(|n| (self.low..=self.high).contains(n)),
            _ => None,
        }
    }
    pub fn ask(&self, c: &Catalog) -> Effect {
        let title = c.label(&self.key);
        let numbers = self.numbers.clone();
        let clock = numbers.len() == 2;
        let (low, high) = if clock {
            (2, 1441)
        } else {
            (self.low, self.high)
        };
        let s = |k| word(&c.locale, k);
        let hint = s("own.range")
            .replace("{low}", &c.option_text(&self.key, low))
            .replace("{high}", &c.option_text(&self.key, high));
        let refused = self.refused;
        let hint = if refused {
            s("own.refused").replace("{hint}", &hint)
        } else {
            hint
        };
        let units = [s("own.unit.h"), s("own.unit.m")];
        let (close, cancel, accept) = (s("action.close"), s("action.cancel"), s("own.use"));
        Effect::Ask(
            "custom",
            Ask::Dialog(Box::new(move |setter, m, room, skin| {
                let mut d = Dialog::build(
                    Prompt {
                        title: &title,
                        close: &close,
                        body: "",
                        answer: Answer::Page {
                            width: 464.,
                            height: 0.,
                            sizing: Sizing::Fixed,
                            maximise: None,
                        },
                    },
                    setter,
                    m,
                    room.flow,
                    skin,
                )?;
                let t = &mut d.tree;
                t.add(
                    d.body,
                    Style::default(),
                    Some(Box::new(Label::new(
                        hint,
                        Role::Body,
                        if refused {
                            Token::Danger
                        } else {
                            Token::Secondary
                        },
                    ))),
                )
                .unwrap();
                let r = t
                    .add(
                        d.body,
                        Style::of(Kind::Row {
                            gap: 6.,
                            place: Place::Centre,
                        })
                        .pad(Edges::of(8., 0.)),
                        None,
                    )
                    .unwrap();
                let mut first = None;
                for (i, n) in numbers.into_iter().enumerate() {
                    if i > 0 {
                        t.add(
                            r,
                            Style::default(),
                            Some(Box::new(Label::new(":", Role::Body, Token::Ink))),
                        );
                    }
                    let name = if clock {
                        format!("{title} - {}", units[i])
                    } else {
                        title.clone()
                    };
                    let spin = Number::new(
                        name,
                        n,
                        Bounds {
                            least: 0,
                            most: if clock { 99 } else { i32::MAX.into() },
                            step: 1,
                        },
                    );
                    let id = t.add(r, Style::default(), Some(Box::new(spin))).unwrap();
                    first.get_or_insert(id);
                }
                let bar = t
                    .add(
                        d.card,
                        wrap().place(Place::End).pad(Edges {
                            top: 12.,
                            ..Default::default()
                        }),
                        None,
                    )
                    .unwrap();
                let mut add = |name, w| {
                    t.add(
                        bar,
                        Style::default(),
                        Some(Box::new(Spoken(Button::new(name, w)))),
                    )
                };
                d.cancel = add(cancel, Weight::Plain);
                d.accept = add(accept, Weight::Primary);
                d.default = d.accept;
                let mut size = d.room;
                size.height = t.tall(size.width, m);
                d.arrange(setter, m, size, &title)?;
                d.focus(&Clock::new(Motion::Nothing), first.unwrap(), By::Keyboard);
                Ok(d)
            })),
        )
    }
    pub fn route(&mut self, s: &Session, event: Option<&Event>) {
        let clock = Clock::new(Motion::Nothing);
        let mut press = None;
        let owner = s.with_window(|w| w.number()).unwrap_or_default();
        s.with_dialog(|d| {
            if let Some(e) = event {
                let i = input::translate(e);
                let mut target = match e {
                    Event::Pointer(
                        Pointer::Down { at, .. } | Pointer::Up { at, .. } | Pointer::Moved(at),
                    ) => d.tree.at(*at),
                    _ => d.focus,
                };
                if matches!(i, Some(Input::Down(_))) {
                    self.down = target;
                    if let Some(id) = target {
                        d.focus(&clock, id, By::Pointer)
                    }
                } else if matches!(i, Some(Input::Up(_) | Input::Move(_))) {
                    target = self.down.or(target)
                }
                if let Some(id) = target {
                    if d.tree.get::<Number>(id).is_some() {
                        input::editor(&mut d.tree, id, &clock, d.room, e, i, owner);
                    } else if let Some(i) = i
                        && d.tree.get::<Spoken<Button>>(id).is_some()
                        && controls::tell::<Spoken<Button>>(&mut d.tree, id, &clock, d.room.flow, i)
                            .event
                            .is_some()
                    {
                        press = Some(id)
                    }
                }
                if matches!(i, Some(Input::Up(_) | Input::Lost)) {
                    self.down = None
                }
            }
            let ids: Vec<_> = d
                .stops()
                .into_iter()
                .filter(|id| d.tree.get::<Number>(*id).is_some())
                .collect();
            for (n, id) in self.numbers.iter_mut().zip(ids) {
                d.tree.change::<Number>(id, |spin| {
                    let old = spin.now();
                    *n = spin.editor().number(old, 0, i32::MAX.into());
                    None
                });
            }
        });
        if let Some(id) = press {
            s.press(id)
        }
    }
}
#[test]
fn custom_time_round_trips_and_wont_roll_to_tomorrow() {
    let c = Catalog::default();
    let mut own = Custom::new(
        &c,
        &crate::tests::map(r#"{"key":"anchor_at_1","custom":[2,1441],"value":1441}"#),
    )
    .unwrap();
    assert_eq!(own.numbers, [23, 59]);
    assert_eq!(own.value(), Some(1441));
    own.numbers[0] = 24;
    assert_eq!(own.value(), None);
}
