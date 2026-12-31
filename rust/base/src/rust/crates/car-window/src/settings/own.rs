//! SettingsOwn: amounts use the schema's unit and prefix. Only check-setting
//! decides whether the composed value is allowed and what is stored.
use super::*;
pub const CUSTOM: &str = "\u{1}own";
fn unit(kind: &str, unit: &str) -> Option<i64> {
    match (kind, unit) {
        ("duration", "s") => Some(1),
        ("duration", "m") => Some(60),
        ("duration", "h") => Some(3600),
        ("count" | "number", "") => Some(1),
        ("count" | "number", "k") => Some(1000),
        ("count" | "number", "m") => Some(1_000_000),
        _ => None,
    }
}
pub fn amount(c: &Map, value: &str) -> Option<i64> {
    let kind = text(c, "kind")?;
    let (digits, suffix) = if kind == "duration" {
        (value.get(1..)?, value.get(..1)?)
    } else {
        let v = value.strip_prefix(text(c, "prefix").unwrap_or_default())?;
        if v.ends_with(['k', 'm']) {
            v.split_at(v.len() - 1)
        } else {
            (v, "")
        }
    };
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i64>().ok()?.checked_mul(unit(kind, suffix)?)
}
fn number_label(w: &Words<'_>, c: &Map, n: i64, key: Option<&str>, language: &str) -> String {
    if text(c, "kind") == Some("duration") {
        if n >= 86400 && n % 86400 == 0 {
            return w.field("time.days", "n", n / 86400);
        }
        return advanced::duration(w, n);
    }
    let mut digits = n.to_string();
    if key.is_none() || key != text(c, "amount") {
        let sep = match language {
            "fr" => '\u{202f}',
            "ru" | "pl" | "uk" | "cs" | "hu" => '\u{a0}',
            "it" | "tr" | "es" | "de" | "pt-BR" | "vi" | "id" => '.',
            "fa" => '٬',
            _ => ',',
        };
        let mut i = digits.len();
        while i > 3 {
            i -= 3;
            digits.insert(i, sep)
        }
    }
    key.map(|key| w.field(key, "n", &digits)).unwrap_or(digits)
}
pub fn label(w: &Words<'_>, c: &Map, v: &str, language: &str) -> String {
    if text(c, "kind") == Some("days") {
        return v
            .split(',')
            .map(|d| {
                w.data
                    .lookup(w.locale, &format!("day.{d}"))
                    .unwrap_or_else(|| d.into())
            })
            .collect::<Vec<_>>()
            .join(&w.s("own.days_join"));
    }
    amount(c, v)
        .map(|n| {
            number_label(
                w,
                c,
                n,
                text(c, "label").or_else(|| text(c, "amount")),
                language,
            )
        })
        .unwrap_or_else(|| v.into())
}
pub fn hint(w: &Words<'_>, c: &Map, lang: &str) -> String {
    match text(c, "kind") {
        Some("clock") => w.s("own.clock"),
        Some("days") => w.s("own.days"),
        _ => {
            let end = |k| number_label(w, c, number(c, k) as i64, text(c, "amount"), lang);
            w.s("own.range")
                .replace("{low}", &end("min"))
                .replace("{high}", &end("max"))
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum InputValue {
    Time(i64, i64),
    Days(Vec<(String, bool)>, Option<String>),
    Amount {
        count: i64,
        step: i64,
        prefix: String,
        units: Vec<String>,
        selected: usize,
        wide: bool,
    },
}
impl InputValue {
    pub fn read(c: &Map, current: &str) -> Self {
        let kind = text(c, "kind").unwrap_or_default();
        match kind {
            "clock" => {
                let (h, m) = current
                    .split_once(':')
                    .and_then(|(h, m)| Some((h.parse::<u32>().ok()?, m.parse::<u32>().ok()?)))
                    .unwrap_or_default();
                Self::Time(h.min(99).into(), m.min(99).into())
            }
            "days" => {
                let named = object(c, "named");
                let days = named
                    .filter(|n| n.contains_key(current))
                    .map(|n| list(n, current))
                    .unwrap_or_else(|| current.split(',').collect());
                let end = named.and_then(|n| list(n, "weekdays").last().map(|s| s.to_string()));
                Self::Days(
                    list(c, "days")
                        .iter()
                        .map(|&s| (s.into(), days.contains(&s)))
                        .collect(),
                    end,
                )
            }
            _ => {
                let amount = amount(c, current).unwrap_or_else(|| number(c, "min") as i64);
                let units = list(c, "units");
                let mut selected = 0;
                let mut prefix = String::new();
                let (count, step, units) = if kind == "duration" {
                    selected = units
                        .iter()
                        .rposition(|u| unit(kind, u).is_some_and(|size| amount % size == 0))
                        .unwrap_or(0);
                    let size = units.get(selected).and_then(|v| unit(kind, v)).unwrap_or(1);
                    (
                        amount / size,
                        1,
                        units.into_iter().map(String::from).collect(),
                    )
                } else {
                    prefix = text(c, "prefix").unwrap_or_default().into();
                    (
                        amount,
                        units.first().and_then(|u| unit(kind, u)).unwrap_or(1),
                        vec![],
                    )
                };
                Self::Amount {
                    count: count.clamp(0, 999999999),
                    step,
                    prefix,
                    units,
                    selected,
                    wide: kind == "count",
                }
            }
        }
    }
    pub fn compose(&self) -> String {
        match self {
            Self::Time(h, m) => format!("{h:02}:{m:02}"),
            Self::Days(days, _) => days
                .iter()
                .filter(|d| d.1)
                .map(|d| d.0.as_str())
                .collect::<Vec<_>>()
                .join(","),
            Self::Amount {
                count,
                prefix,
                units,
                selected,
                ..
            } => format!("{}{count}", units.get(*selected).unwrap_or(prefix)),
        }
    }
}
#[derive(Clone)]
pub struct Own {
    pub key: Key,
    pub name: String,
    pub title: String,
    pub hint: String,
    initial: InputValue,
    pub input: InputValue,
    pub invalid_number: Option<String>,
    pub refused: bool,
    pub checking: bool,
    submitted: String,
    /// Use was pressed, and it is not asked for yet: an answer of a dialog that was closed is still to come.
    pub wanted: bool,
}
impl Own {
    pub fn new(m: &Model, w: &Words<'_>, key: Key, name: &str) -> Option<Self> {
        let c = object(m.field(name)?, "custom")?;
        let input = InputValue::read(c, m.get(name));
        Some(Self {
            key,
            name: name.into(),
            title: field_name(w, name),
            hint: hint(w, c, &m.language(w)),
            invalid_number: None,
            initial: input.clone(),
            input,
            refused: false,
            checking: false,
            submitted: String::new(),
            wanted: false,
        })
    }
    pub fn unfinished(&self) -> bool {
        self.invalid_number.is_some() || self.input != self.initial
    }
    pub fn draft(&self) -> String {
        self.invalid_number
            .clone()
            .unwrap_or_else(|| self.input.compose())
    }
    pub fn edited(&mut self) -> bool {
        if self.checking && self.submitted != self.draft() {
            self.checking = false;
            self.refused = false;
            return true;
        }
        false
    }
    pub fn check(&mut self, out: &mut Vec<Effect>) {
        if self.checking {
            return;
        }
        self.checking = true;
        self.submitted = self.draft();
        out.push(call(
            "check-setting",
            "check-setting",
            encode(&body([
                ("name", self.name.clone().into()),
                ("value", self.submitted.clone().into()),
            ])),
            // DashboardData.CallAsync: asked whatever else is in flight.
            Work::Beside,
        ))
    }
    pub fn apply(&mut self, a: &Answer, m: &mut Model) -> bool {
        if self.edited() {
            return false;
        }
        self.checking = false;
        if let Some(stored) = ok(a)
            .and_then(|o| object(o, "result"))
            .and_then(|r| text(r, "value"))
        {
            if m.field(&self.name)
                .is_some_and(|f| !list(f, "choices").contains(&stored))
            {
                m.previous.insert(self.name.clone(), stored.into());
            }
            m.set(&self.name, stored.into());
            true
        } else {
            self.refused = true;
            false
        }
    }
}

impl Settings {
    pub(super) fn check_own(&mut self, asked: bool, out: &mut Vec<Effect>) {
        let Some(own) = &mut self.own else { return };
        own.edited();
        own.wanted |= asked && !own.checking;
        if own.wanted && !self.own_out {
            own.wanted = false;
            self.own_out = true;
            own.check(out)
        }
    }
}
