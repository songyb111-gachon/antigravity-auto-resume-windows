//! EditorValues and ChangesJson. Keep the wire value separate from every display label.
use super::*;
use car_ui::controls::number::Bounds;

pub fn string(v: &Value) -> Option<&str> {
    if let Value::Str(s) = v {
        s.as_str()
    } else {
        None
    }
}
pub fn map(v: &Value) -> Option<&Map> {
    if let Value::Object(m) = v {
        Some(m)
    } else {
        None
    }
}
pub fn list<'a>(m: &'a Map, key: &str) -> Vec<&'a str> {
    items(m, key).iter().filter_map(string).collect()
}
pub fn body(entries: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    Value::Object(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
}
pub fn encode(value: &Value) -> String {
    car_machine::json::to_string(
        value,
        &car_machine::json::Options::wire().separators(",", ":"),
    )
    .expect("finite settings")
}
pub fn field_name(w: &Words<'_>, name: &str) -> String {
    w.data
        .lookup(w.locale, &format!("field.{name}"))
        .unwrap_or_else(|| {
            let raw = name
                .strip_prefix("recover_")
                .or_else(|| name.strip_prefix("notify_"))
                .unwrap_or(name)
                .replace('_', " ");
            let mut chars = raw.chars();
            chars
                .next()
                .map(|first| format!("{}{}", first.to_uppercase(), chars.as_str()))
                .unwrap_or_default()
        })
}
pub fn bounds(field: &Map) -> Bounds {
    let least = number(field, "min") as i64;
    let max = if field.contains_key("max") {
        number(field, "max") as i64
    } else {
        100
    }
    .max(least);
    let most = if limited(field) {
        (number(field, "ceiling") as i64).clamp(least, max)
    } else {
        max
    };
    Bounds {
        least,
        most,
        step: 1,
    }
}
pub fn limited(f: &Map) -> bool {
    yes(f, "managed")
        && text(f, "type") == Some("integer")
        && matches!(f.get("ceiling"), Some(Value::Int(_) | Value::Float(_)))
}
pub fn held(f: &Map) -> bool {
    yes(f, "managed") && !limited(f)
}
pub fn needs_you(name: &str) -> bool {
    name.starts_with("notify_needs_you_") || matches!(name, "stall_after" | "needs_you_sound")
}
#[derive(Default)]
pub struct Model {
    pub schema: Map,
    pub values: Map,
    pub baseline: Map,
    pub startup: bool,
    pub registered: Option<bool>,
    pub reasons: Vec<String>,
    pub previous: std::collections::HashMap<String, String>,
    pub observed: Option<Map>,
    pub note: bool,
}
impl Model {
    pub fn load(schema: &[Value], settings: &Map) -> Self {
        let mut m = Self::default();
        for f in schema.iter().filter_map(map) {
            let Some(n) = text(f, "name") else { continue };
            let group = text(f, "group").unwrap_or_default();
            if !matches!(
                group,
                "limits" | "windows" | "recovery" | "notifications" | "appearance" | "continuation"
            ) && n != "interface_language"
            {
                continue;
            }
            let value = if n == "notices_stay" {
                let chosen = list(settings, n);
                Value::Array(
                    list(f, "kinds")
                        .into_iter()
                        .filter(|k| chosen.contains(k))
                        .map(Value::from)
                        .collect(),
                )
            } else if n == "custom_message"
                || n.starts_with("custom_message_") && n != "custom_message_mode"
            {
                if let Some(c) = text(f, "category") {
                    m.reasons.push(c.into())
                }
                continuation::stored(text(settings, n).unwrap_or_default())
            } else {
                match text(f, "type") {
                    Some("boolean") => Value::Bool(yes(settings, n)),
                    Some("integer") => Value::from(bounds(f).kept(if settings.contains_key(n) {
                        number(settings, n) as i64
                    } else {
                        bounds(f).least
                    })),
                    Some("string") if f.contains_key("choices") => {
                        let choices = list(f, "choices");
                        let mut val = text(settings, n);
                        if let Some(current) = val
                            && !choices.contains(&current)
                        {
                            if object(f, "custom").is_some() && !current.is_empty() {
                                m.previous.insert(n.into(), current.into());
                            } else {
                                val = None
                            }
                        }
                        if n == "continuation_style" && val.is_none() {
                            val = Some("standard")
                        }
                        val.or_else(|| choices.first().copied())
                            .map_or(Value::Null, Value::from)
                    }
                    _ => continue,
                }
            };
            m.schema.insert(n.into(), Value::from(f.clone()));
            m.values.insert(n.into(), value);
        }
        m.baseline = m.values.clone();
        m
    }
    pub fn get(&self, name: &str) -> &str {
        text(&self.values, name).unwrap_or_default()
    }
    pub fn field(&self, name: &str) -> Option<&Map> {
        object(&self.schema, name)
    }
    pub fn fields(&self) -> impl Iterator<Item = (&str, &Map)> {
        self.schema
            .iter()
            .filter_map(|(k, v)| Some((k.as_str()?, map(v)?)))
    }
    pub fn on(&self, name: &str) -> bool {
        yes(&self.values, name)
    }
    pub fn allowed(&self, n: &str) -> bool {
        let Some(f) = self.field(n) else { return false };
        if held(f) {
            return false;
        }
        if text(f, "group") == Some("notifications")
            && !yes(f, "master")
            && (text(f, "type") == Some("boolean") || needs_you(n))
        {
            let master = self.fields().find(|(_, field)| yes(field, "master"));
            if master.is_some_and(|(name, _)| !self.on(name)) {
                return false;
            }
            if needs_you(n)
                && self.field("notify_needs_you").is_some()
                && !self.on("notify_needs_you")
            {
                return false;
            }
        }
        true
    }
    pub fn set(&mut self, name: &str, value: Value) {
        if self.allowed(name) {
            self.values.insert(name.into(), value);
        }
    }
    pub fn stay(&mut self, kind: &str) {
        if let Some(f) = self.field("notices_stay") {
            let was = list(&self.values, "notices_stay");
            let chosen = list(f, "kinds")
                .into_iter()
                .filter(|id| was.contains(id) != (*id == kind))
                .map(Value::from)
                .collect();
            self.set("notices_stay", Value::Array(chosen));
        }
    }
    pub fn know(&mut self, status: &Map) {
        if let Some(Value::Bool(registered)) = status.get("startup_enabled") {
            if self.startup == self.registered.unwrap_or(false) {
                self.startup = *registered
            }
            self.registered = Some(*registered);
        }
    }
    pub fn dirty(&self) -> bool {
        self.startup != self.registered.unwrap_or(false) || self.values != self.baseline
    }
    pub fn changes(&self) -> Value {
        Value::Object(
            self.values
                .iter()
                .filter(|(n, v)| {
                    self.baseline.get(*n) != Some(*v)
                        && n.as_str()
                            .and_then(|k| self.field(k))
                            .is_some_and(|f| !held(f))
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        )
    }
    pub fn observe(&mut self, current: &Map, saving: Option<&Map>) -> bool {
        self.observed = Some(current.clone());
        self.note = ["interface_language", "theme", "design"]
            .iter()
            .any(|k| current.contains_key(*k) && self.baseline.get(*k) != current.get(*k));
        let schema: Vec<_> = self.schema.values().cloned().collect();
        let latest = Self::load(&schema, current);
        let mut changed = false;
        for (key, value) in latest.values {
            if !current.contains_key(&key)
                || saving.is_some_and(|sent| sent.contains_key(&key))
                || self.baseline.get(&key) == Some(&value)
            {
                continue;
            }
            // A simultaneous local edit wins in the editor. Diff it against what
            // is on disk now, even if the person changes it back before Save.
            if self.values.get(&key) == self.baseline.get(&key) {
                if let Some(name) = key.as_str()
                    && let Some(custom) = latest.previous.get(name)
                {
                    self.previous.insert(name.to_owned(), custom.clone());
                }
                self.values.insert(key.clone(), value.clone());
                changed = true;
            }
            self.baseline.insert(key, value);
        }
        changed
    }
    pub fn language(&self, w: &Words<'_>) -> String {
        match self.get("interface_language") {
            "" | "system" => system(w).into(),
            l => l.into(),
        }
    }
    pub fn label(&self, w: &Words<'_>, n: &str, v: &str) -> String {
        let endonym = |lang: &str| {
            w.data
                .words
                .as_ref()
                .and_then(|t| map(&t.endonyms))
                .and_then(|m| text(m, lang))
                .or_else(|| car_words::l10n::endonym(lang))
                .unwrap_or(lang)
                .to_owned()
        };
        if matches!(n, "interface_language" | "continuation_language") {
            return match v {
                "system" => w.field("choice.language.system", "language", endonym(system(w))),
                "follow" => w.field(
                    "choice.continuation_language.follow",
                    "language",
                    endonym(&self.language(w)),
                ),
                _ => endonym(v),
            };
        }
        if let Some(f) = self.field(n) {
            if let Some(label) = object(f, "labels").and_then(|labels| text(labels, v)) {
                return label.into();
            }
            if let Some(k) = object(f, "keys").and_then(|keys| text(keys, v)) {
                return w.data.lookup(w.locale, k).unwrap_or_else(|| v.into());
            }
            if let Some(custom) = object(f, "custom")
                && !list(f, "choices").contains(&v)
            {
                return own::label(w, custom, v, &self.language(w));
            }
        }
        let prefix = match n {
            "theme" | "panel_theme" | "design" => format!("choice.{n}."),
            "custom_message_mode" => "choice.custom_mode.".into(),
            "continuation_style" => "choice.style.".into(),
            _ => "choice.".into(),
        };
        w.data
            .lookup(w.locale, &format!("{prefix}{v}"))
            .unwrap_or_else(|| v.into())
    }
}
fn system<'a>(w: &'a Words<'_>) -> &'a str {
    w.data
        .words
        .as_ref()
        .and_then(|t| string(&t.system_language))
        .unwrap_or(w.locale)
}
