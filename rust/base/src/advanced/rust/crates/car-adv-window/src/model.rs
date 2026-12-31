//! Keep the last accepted listing separate from dialogs and in-flight changes.
use car_machine::json::{self, Map, Value};
use car_window::{
    bridge::{Call, Mode},
    display::{items, number, object, text, yes},
    page::{Effect, Key, Work},
};
use std::collections::{HashMap, HashSet};

/// The host supplies Unix time. If a deadline is farther ahead than
/// the interval we just scheduled, the wall clock has moved backwards.
pub fn due(now: f64, next: f64, period: f64) -> bool {
    now >= next || now + period < next
}
/// The language preference as the bridge takes it ("system" too), for what is asked of this edition: the resolved `locale`
/// is for layout, embedded values and clocks. None where the window is not in the language it stands for - its words came
/// late, and it waits to reopen (AdvancedPage.cs LocaleArgument, openedLate) - so its own is asked for meanwhile.
pub fn preference(d: &car_window::data::Data, locale: &str) -> Option<String> {
    d.words
        .as_ref()
        .filter(|w| w.language.as_str() == Some(locale))
        .and_then(|s| string(&s.preference))
        .map(String::from)
}
pub fn maps<'a>(m: &'a Map, k: &str) -> impl Iterator<Item = &'a Map> {
    items(m, k).iter().filter_map(|v| {
        if let Value::Object(o) = v {
            Some(o)
        } else {
            None
        }
    })
}
pub fn string(v: &Value) -> Option<&str> {
    if let Value::Str(s) = v {
        s.as_str()
    } else {
        None
    }
}
pub fn ids(m: &Map, k: &str) -> Vec<String> {
    items(m, k)
        .iter()
        .filter_map(string)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}
pub fn int(m: &Map, k: &str) -> i32 {
    number(m, k) as i32
}
pub fn get<'a>(m: &'a Map, k: &str) -> &'a str {
    text(m, k).unwrap_or_default()
}
pub fn fields<const N: usize>(pairs: [(&str, Value); N]) -> Map {
    pairs.into_iter().map(|(k, v)| (k.into(), v)).collect()
}
pub fn call(cmd: Key, args: Map, action: bool) -> Effect {
    let argument = json::to_string(
        &Value::Object(args),
        &json::Options::wire().separators(",", ":"),
    )
    .expect("finite request");
    Effect::Call(
        cmd,
        Call {
            command: cmd.into(),
            argument,
            mode: Mode::Edition { action },
        },
        if action { Work::Action } else { Work::Read },
    )
}
pub fn standing(row: &Map) -> bool {
    matches!(get(row, "state"), "armed" | "shadow")
}
pub fn kept(row: &Map) -> bool {
    get(row, "state") == "armed" && yes(row, "keep_on")
}
// The shell uses static names. Intern only the ordinal control names, once
// per high-water mark across windows. No user data goes into this pool.
pub fn slot(prefix: Key, i: usize) -> Key {
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<HashMap<Key, Vec<Key>>>> = OnceLock::new();
    let mut pool = NAMES.get_or_init(Default::default).lock().unwrap();
    let slots = pool.entry(prefix).or_default();
    while slots.len() <= i {
        slots.push(format!("{prefix}{}", slots.len()).leak());
    }
    slots[i]
}

#[derive(Default)]
pub struct Catalog {
    pub targets: std::cell::RefCell<HashMap<Key, String>>,
    pub seats: std::cell::RefCell<HashMap<Key, Vec<Option<String>>>>,
    pub locale: String,
    pub preference: Option<String>,
    pub words: Map,
    pub list: Map,
    pub open: String,
    pub requested: Option<String>,
    pub statements: HashMap<String, Map>,
    pub unread: HashSet<String>,
    pub cards: HashMap<Key, Map>,
}
/// How long a message of a person's own may be, and how long with *Longer messages* on
/// (`car_policy::classify::continuation::prompt_limit`; car-adv-control's tests/longest_words.rs holds the two together).
pub const ORDINARY_WORDS: usize = 2000;
pub const LONGEST_WORDS: usize = 29962;

impl Catalog {
    pub fn bind(&self, key: Key, id: impl ToString) -> Key {
        self.targets.borrow_mut().insert(key, id.to_string());
        key
    }
    /// The number of each row's controls. A row keeps its own while the card is there, so the keyboard on its button stays
    /// with that row when another goes; the number of one that went is free from the next time on.
    pub fn seats(&self, group: Key, ids: impl IntoIterator<Item = String>) -> Vec<usize> {
        let ids: Vec<_> = ids.into_iter().collect();
        let mut groups = self.seats.borrow_mut();
        let seats = groups.entry(group).or_default();
        let free = (0..seats.len()).filter(|&i| seats[i].is_none());
        let mut free = free.collect::<Vec<_>>().into_iter();
        let mut taken = HashSet::new();
        let mut numbers = vec![];
        for id in &ids {
            let at = seats.iter().position(|s| s.as_ref() == Some(id));
            numbers.push(at.filter(|&at| taken.insert(at)))
        }
        for (i, seat) in seats.iter_mut().enumerate() {
            if !taken.contains(&i) {
                *seat = None
            }
        }
        let mut found = vec![];
        for (number, id) in numbers.into_iter().zip(ids) {
            let at = number.or_else(|| free.next()).unwrap_or(seats.len());
            if at == seats.len() {
                seats.push(None)
            }
            seats[at] = Some(id);
            found.push(at)
        }
        found
    }
    pub fn target(&self, key: Key) -> Option<String> {
        self.targets.borrow().get(key).cloned()
    }
    pub fn word(&self, key: &str) -> String {
        text(&self.words, key).unwrap_or("").to_owned()
    }
    pub fn w(&self, key: &str) -> String {
        self.word(&format!("page.{key}"))
    }
    pub fn fill(&self, key: &str, token: &str, value: impl ToString) -> String {
        self.w(key)
            .replace(&format!("{{{token}}}"), &self.embed(value))
    }
    pub fn embed(&self, v: impl ToString) -> String {
        car_words::l10n::embedded(&Value::from(v.to_string()), &self.locale)
    }
    pub fn name(&self, id: &str) -> String {
        text(&self.words, &format!("name.{id}"))
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .into()
    }
    /// Beside a message that may have only the ordinary length: where more is turned on (discussion #84).
    pub fn longer(&self, most: usize) -> Option<String> {
        let said = self
            .fill("resets.longer", "most", LONGEST_WORDS)
            .replace("{name}", &self.embed(self.name("long_reset_message")))
            .replace("{page}", &self.embed(self.w("nav")));
        (most == ORDINARY_WORDS && !said.is_empty()).then_some(said)
    }
    pub fn names(&self, ids: &[String]) -> String {
        ids.iter()
            .map(|s| self.name(s))
            .collect::<Vec<_>>()
            .join(", ")
    }
    pub fn rows(&self) -> impl Iterator<Item = &Map> {
        maps(&self.list, "capabilities").filter(|m| !get(m, "id").is_empty())
    }
    pub fn row(&self) -> Option<&Map> {
        self.rows().find(|m| get(m, "id") == self.open)
    }
    pub fn select(&mut self, id: String) {
        if id != self.open {
            self.targets.get_mut().clear();
            self.seats.get_mut().clear();
            self.open = id;
            self.cards.clear();
        }
    }
    pub fn adopt(&mut self, result: Map) {
        self.list = if yes(&result, "done")
            && matches!(result.get("capabilities"), Some(Value::Array(_)))
        {
            result
        } else {
            Map::new()
        };
        if !self.list.is_empty() && self.row().is_none() {
            let asked = self.requested.take();
            let first = self
                .rows()
                .next()
                .map(|r| get(r, "id").to_owned())
                .unwrap_or_default();
            let selected = asked
                .filter(|id| self.rows().any(|m| get(m, "id") == id))
                .unwrap_or(first);
            self.select(selected)
        }
    }
    pub fn read_statement(&mut self, id: &str, m: Map) {
        if yes(&m, "done") && text(&m, "capability") == Some(id) {
            self.unread.remove(id);
            self.statements.insert(id.into(), m);
        } else {
            self.statements.remove(id);
            self.unread.insert(id.into());
        }
    }
    pub fn statement(&self) -> Option<&Map> {
        self.statements.get(&self.open)
    }
    pub fn locale_args(&self, id: Option<&str>) -> Map {
        let mut args = Map::new();
        if let Some(id) = id {
            args.insert("capability".into(), id.into());
        }
        let locale = self.preference.as_ref().unwrap_or(&self.locale);
        if !locale.is_empty() {
            args.insert("locale".into(), locale.clone().into());
        }
        args
    }
    pub fn generation(&self) -> Value {
        int(&self.list, "generation").into()
    }
    pub fn capability(&self) -> Map {
        fields([("capability", self.open.clone().into())])
    }
    pub fn policy(&self) -> Option<Key> {
        let p = object(&self.list, "policy")?;
        if yes(p, "forbid") {
            Some("policy.forbid")
        } else if matches!(p.get("allowed"), Some(Value::Array(_)))
            && !ids(p, "allowed").contains(&self.open)
        {
            Some("policy.not_allowed")
        } else if yes(p, "force_shadow") {
            Some("policy.shadow_only")
        } else {
            None
        }
    }
    pub fn admits(&self, state: &str) -> bool {
        match self.policy() {
            None => true,
            Some("policy.shadow_only") => state == "shadow",
            _ => false,
        }
    }
    pub fn allowed(&self, key: Key) -> bool {
        if key == "all_off" {
            return true;
        }
        let Some(row) = self.row() else { return false };
        match key {
            "turn_on" | "watch" => {
                let state = if key == "turn_on" { "armed" } else { "shadow" };
                self.statement().is_some() && self.admits(state) && get(row, "state") != state
            }
            "turn_off" => matches!(get(row, "stored"), "armed" | "shadow"),
            _ => false,
        }
    }
    pub fn state(&self, row: &Map) -> String {
        if kept(row) {
            return self.w("keep_on");
        }
        self.word(match get(row, "state") {
            "armed" => "state.armed",
            "shadow" => "state.shadow",
            _ => "state.off",
        })
    }
    pub fn refusal(&self, r: &Map) -> String {
        self.w(match get(r, "refusal") {
            "forbidden_by_policy" => "policy.forbid",
            "not_allowed_by_policy" => "policy.not_allowed",
            "shadow_forced_by_policy" => "policy.shadow_only",
            "stale_generation" | "stale_revision" | "stale_confirmation" => "refused.changed",
            "requirement_refused" => "refused.requirement",
            "failed_here" => "refused.failed_here",
            "requirement_failed_here" => "refused.requirement_failed_here",
            "" | "state_unavailable" => "refused.unavailable",
            _ => "refused.other",
        })
    }
}
