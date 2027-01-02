//! The nine product rows understood by car-window's compatibility model.
//! Read only facts the caller supplied. A public view has no home path.
use car_machine::{
    json::{Map, Value},
    pyval,
};
use car_words::l10n;

fn field<'a>(map: &'a Map, key: &str) -> Option<&'a str> {
    map.get(key).and_then(pyval::text)
}

fn number(map: &Map, key: &str) -> Option<i64> {
    let Value::Int(value) = map.get(key)? else {
        return None;
    };
    value.as_i64().filter(|n| *n >= 0)
}

struct Words<'a>(&'a str);

impl Words<'_> {
    fn say(&self, key: &str) -> String {
        l10n::text(key, self.0, &[]).unwrap_or_default()
    }

    fn embed(&self, value: impl ToString) -> String {
        l10n::embedded(&Value::from(value.to_string()), self.0)
    }

    fn counts(&self, view: &Map, key: &str) -> Option<String> {
        let Value::Object(counts) = view.get(key)? else {
            return None;
        };
        let first = match (key, field(counts, "state")?) {
            (_, "none_yet") => return Some(format!("compat.{key}.none_yet")),
            ("reported", "rejected") => return Some("compat.reported.rejected".into()),
            ("reported", "reported") => "worked",
            ("local", "counted") => "recovered",
            _ => return None,
        };
        let mut line = self.say(&format!("compat.{key}.counts"));
        for label in [first, "failed", "neither"] {
            line = line.replace(&format!("{{{label}}}"), &self.embed(number(counts, label)?));
        }
        if key == "reported"
            && let Some(both) = number(counts, "both").filter(|n| *n > 0)
        {
            line.push_str(" · ");
            line.push_str(
                &self
                    .say("compat.reported.both")
                    .replace("{both}", &self.embed(both)),
            );
        }
        Some(line)
    }

    fn source(&self, view: &Map) -> Option<String> {
        let Value::Object(data) = view.get("compatibility_data")? else {
            return None;
        };
        let source = match field(data, "source")? {
            "cache" => self.say("compat.source.cache"),
            "bundled" => self.say("compat.source.bundled"),
            "none" => return Some("compat.source.none".into()),
            _ => return None,
        };
        Some(match number(data, "sequence") {
            Some(n) => self
                .say("compat.source_sequence")
                .replace("{source}", &source)
                .replace("{sequence}", &self.embed(n)),
            None => source,
        })
    }

    fn version(&self, view: &Map) -> Option<String> {
        let source = match field(view, "version_source")? {
            "running" => "desktop.found.running",
            "default_folder" => "desktop.found.default_folder",
            "none" => "desktop.found.none",
            _ => return None,
        };
        let version = field(view, "version")
            .map(|v| self.embed(v))
            .unwrap_or_else(|| self.say("diag.unknown"));
        Some(
            self.say("desktop.version_from")
                .replace("{source}", &self.say(source))
                .replace("{version}", &version),
        )
    }
}

fn row(label: &str, value: Option<String>) -> Value {
    Value::Object(Map::from_iter([
        ("label".into(), label.into()),
        ("value".into(), value.map_or(Value::Null, Value::from)),
    ]))
}

pub(super) fn card(map: &mut Map, home: Option<&str>, relay: &str, locale: &str) {
    let words = Words(locale);
    let said = [
        "VERIFIED",
        "CHECKED",
        "COMPATIBLE",
        "FAILED_HERE",
        "INCOMPATIBLE",
    ];
    let verdict = field(map, "compatibility")
        .filter(|word| said.contains(word))
        .unwrap_or("UNKNOWN");
    let cli = match map.get("agy_found") {
        Some(Value::Bool(true)) => Some("check.found".into()),
        Some(Value::Bool(false)) => Some("check.not_found".into()),
        _ => None,
    };
    // What to do about a running app whose relay is not on comes first, since nothing is sent meanwhile. 0.1.4 says
    // both in the quiet lines under the rows, never in a box of their own.
    let mut meanings = Vec::new();
    if relay == "no_answer" {
        meanings.push(Value::from("desktop.relay_missing"));
    }
    if matches!(map.get("agy_found"), Some(Value::Bool(false))) {
        meanings.push(Value::from("desktop.agy_missing"));
    }
    for (key, counted) in [("reported", "reported"), ("local", "counted")] {
        if let Some(Value::Object(data)) = map.get(key)
            && field(data, "state") == Some(counted)
        {
            meanings.push(Value::from(format!("compat.{key}.meaning")));
        }
    }
    let rows = vec![
        row("desktop.home", home.map(|home| words.embed(home))),
        row("desktop.version", words.version(map)),
        row(
            "compat.reported",
            Some(words.counts(map, "reported").unwrap_or_else(|| "-".into())),
        ),
        row(
            "compat.local",
            Some(words.counts(map, "local").unwrap_or_else(|| "-".into())),
        ),
        row("desktop.compat", Some(format!("compat.state.{verdict}"))),
        row("compat.data", words.source(map)),
        row("desktop.relay", Some(format!("desktop.relay.{relay}"))),
        row("compat.route", Some("compat.route.relay".into())),
        row("desktop.agy", cli),
    ];
    map.insert("rows".into(), Value::Array(rows));
    map.insert("meanings".into(), Value::Array(meanings));
}
