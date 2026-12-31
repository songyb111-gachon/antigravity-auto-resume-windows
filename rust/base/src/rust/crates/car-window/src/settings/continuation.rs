use super::*;
use car_platform::ui::{Colour, Rect};
use car_ui::{
    controls::choice::{self, Choice, Group},
    edit::{Counter, Drafts, Field, Kind as EditKind},
    paint::Skin,
    theme::Corner,
    tree::{Paint, Tree},
};

pub const GLOBAL: Key = "setting.custom_message";
pub const LOCAL: Key = "custom.per_reason";
pub const REASON: Key = "custom.edit_for";
pub const PREVIEW: Key = "preview.for";
const STYLES: [Key; 4] = [
    "choice.style.minimal",
    "choice.style.standard",
    "choice.style.detailed",
    "choice.style.custom",
];
pub fn stored(s: &str) -> Value {
    if s.trim().is_empty() {
        Value::Null
    } else {
        s.replace("\r\n", "\n").into()
    }
}
pub struct Continuation {
    pub global: Editor,
    pub local: Editor,
    drafts: Drafts,
    pub reason: String,
    pub preview: String,
    pub read: Option<Map>,
    pub pending: bool,
    /// Whether the section had Custom's card when it was last built: the card comes into view where it had not.
    carded: std::cell::Cell<Option<bool>>,
}
impl Continuation {
    pub fn new(m: &Model, w: &Words<'_>) -> Self {
        let mut global = Editor::new(Field::new(EditKind::Multi, w.s("custom.global_title")));
        global.load(m.get("custom_message"));
        let mut drafts = Drafts::default();
        for reason in &m.reasons {
            drafts.put(reason, m.get(&format!("custom_message_{reason}")))
        }
        let mut local = Editor::new(Field::new(EditKind::Multi, w.s("custom.per_reason_title")));
        let reason = m.reasons.first().cloned().unwrap_or_default();
        drafts.switch(Some(&reason), &mut local);
        Self {
            global,
            local,
            drafts,
            preview: reason.clone(),
            reason,
            read: None,
            pending: true,
            carded: Default::default(),
        }
    }
    pub fn observe(&mut self, before: &Map, m: &Model) {
        let changed = |name: &str| before.get(name) != m.values.get(name);
        if changed("custom_message") {
            self.global.load(m.get("custom_message"));
        }
        for reason in &m.reasons {
            let name = format!("custom_message_{reason}");
            if changed(&name) {
                self.drafts.put(reason, m.get(&name));
                if *reason == self.reason {
                    self.local.load(m.get(&name));
                }
            }
        }
        self.pending |= m.values.keys().filter_map(|k| k.as_str()).any(|k| {
            (k.starts_with("custom_message")
                || k.starts_with("continuation_")
                || k == "interface_language")
                && changed(k)
        });
    }
    pub fn switch(&mut self, value: &str) {
        self.drafts.switch(Some(value), &mut self.local);
        self.reason = value.into();
    }
    pub fn commit(&self, m: &mut Model) {
        m.set("custom_message", stored(self.global.value()));
        let n = format!("custom_message_{}", self.reason);
        let v = self
            .drafts
            .stored(&self.reason, &self.local)
            .map_or(Value::Null, Value::from);
        m.set(&n, v);
    }
    pub fn payload(&self, m: &Model) -> Option<String> {
        if self.preview.is_empty() {
            return None;
        }
        let mut changes = Map::new();
        for k in [
            "interface_language",
            "continuation_language",
            "continuation_style",
            "custom_message_mode",
            "custom_message",
        ] {
            changes.insert(k.into(), m.values.get(k).cloned().unwrap_or(Value::Null));
        }
        for r in &m.reasons {
            let k = format!("custom_message_{r}");
            changes.insert(
                k.as_str().into(),
                m.values.get(k.as_str()).cloned().unwrap_or(Value::Null),
            );
        }
        Some(encode(&body([
            ("category", self.preview.clone().into()),
            ("changes", changes.into()),
        ])))
    }
    pub fn schedule(&mut self, m: &Model, out: &mut Vec<Effect>) {
        self.pending = false;
        if let Some(payload) = self.payload(m) {
            out.push(Effect::Preview(payload))
        }
    }
    pub fn build(&self, rows: &mut Rows, v: &mut View<'_>, stack: Id, m: &Model) {
        let p = card(v, stack, "group.continuation");
        rows.field(v, p, m, "continuation_language");
        caption(v, p, "field.continuation_style");
        let holder = group(v, p, column(choice::gap()).pad(pad(0., 2., 4.)));
        styles(rows, v, holder, m);
        let (quote, source, refusal) = preview(&words(v), self.read.as_ref());
        let custom = m.get("continuation_style") == "custom";
        let before = self.carded.replace(Some(custom));
        if custom {
            let custom = card(v, stack, "choice.style.custom");
            if before == Some(false) {
                v.tree.arrive(custom)
            }
            rows.field(v, custom, m, "custom_message_mode");
            caption(v, custom, "custom.global_title");
            area(v, custom, GLOBAL, &self.global, m.allowed("custom_message"));
            if let Some(f) = m.field("custom_message") {
                policy(v, custom, f)
            }
            if m.get("custom_message_mode") == "per_reason" {
                caption(v, custom, "custom.per_reason_title");
                reason(rows, v, custom, REASON, &self.reason, m);
                let k = format!("custom_message_{}", self.reason);
                area(v, custom, LOCAL, &self.local, m.allowed(&k));
                if let Some(id) = v.nodes.id(LOCAL) {
                    v.tree.belongs(id, &self.reason)
                }
                if let Some(f) = m.field(&k) {
                    policy(v, custom, f)
                }
            }
            optional(v, custom, "preview.refusal", refusal, Token::Danger);
            for k in ["custom.placeholders", "custom.verbatim", "custom.fallback"] {
                help(v, custom, k)
            }
        }
        let p = card(v, stack, "preview.title");
        reason(rows, v, p, PREVIEW, &self.preview, m);
        let b = group(v, p, column(0.).pad(pad(0., 6., 4.)));
        let well = put(v, b, column(0.).pad(Edges::of(12., 14.)), Quote);
        let id = label(
            v,
            well,
            if quote.is_empty() { " ".into() } else { quote },
            Role::Body,
            Token::Ink,
        );
        v.nodes.name("preview.text", id);
        optional(v, p, "preview.source", source, Token::Secondary);
        help(v, p, "preview.note");
    }
}
fn optional(v: &mut View<'_>, parent: Id, key: Key, s: String, ink: Token) {
    let visible = !s.is_empty();
    let id = line(v, parent, s, ink);
    v.nodes.name(key, id);
    v.tree.show(v.tree.holder(id).unwrap(), visible);
}
// A preview can complete between keystrokes. Preserve the two TextFields,
// their selection, focus and IME state when replacing just the answer.
pub fn refresh(v: &mut View<'_>, read: Option<&Map>) {
    let (mut quote, source, refusal) = preview(&words(v), read);
    if quote.is_empty() {
        quote.push(' ')
    }
    for (key, s) in [
        ("preview.text", quote),
        ("preview.source", source),
        ("preview.refusal", refusal),
    ] {
        if let Some(id) = v.nodes.id(key) {
            v.tree.change::<Label>(id, |l| l.set_text(&s));
            if key != "preview.text" {
                v.tree.show(v.tree.holder(id).unwrap(), !s.is_empty())
            }
        }
    }
}
struct Quote;
impl Widget for Quote {
    fn ground(&self, s: &Skin) -> Option<Colour> {
        Some(s.colour(Token::Inset))
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        p.skin.well(p.painter, r, Corner::Control, false)
    }
}
pub fn preview(w: &Words<'_>, result: Option<&Map>) -> (String, String, String) {
    let Some(result) = result else {
        return (w.s("preview.unavailable"), String::new(), String::new());
    };
    let source = text(result, "source")
        .map(|s| w.s(&format!("preview.source.{s}")))
        .unwrap_or_default();
    let refusal = text(result, "refusal")
        .map(|fallback| {
            let reason = text(result, "refusal_code")
                .and_then(|c| w.data.lookup(w.locale, &format!("custom.refusal.{c}")))
                .unwrap_or_else(|| fallback.into())
                .replace(
                    "{placeholder}",
                    text(result, "refusal_detail").unwrap_or_default(),
                )
                .replace("{max}", &w.embed(Counter::custom("").limit));
            w.field("custom.refused", "reason", reason)
        })
        .unwrap_or_default();
    (
        text(result, "text").unwrap_or_default().into(),
        source,
        refusal,
    )
}
fn reason(rows: &mut Rows, v: &mut View<'_>, p: Id, key: Key, selected: &str, m: &Model) {
    let options = m
        .reasons
        .iter()
        .map(|r| {
            (
                r.clone(),
                v.data
                    .lookup(v.locale, &format!("reason.{r}"))
                    .unwrap_or_else(|| r.clone()),
            )
        })
        .collect();
    let title = v.word(key);
    let row = editor_row(v, p, &title, 0.);
    rows.combo(
        v,
        row,
        key,
        dropdown::Pick {
            title,
            options,
            selected,
            live: !m.reasons.is_empty(),
            width: Some(260.),
        },
    );
}
fn styles(rows: &mut Rows, v: &mut View<'_>, p: Id, m: &Model) {
    let Some(f) = m.field("continuation_style") else {
        return;
    };
    let options = list(f, "choices");
    let live = !held(f);
    // Group sets the selected state and roving Tab stop on bare Choices.
    // Mount their Spoken forms so the access tree also gets Radio and help.
    let mut tree = Tree::new(column(0.), None);
    let ids = options
        .iter()
        .map(|s| {
            let b = Choice::new(
                m.label(&words(v), "continuation_style", s),
                v.word(&format!("help.style.{s}")),
            );
            tree.add(tree.root(), Style::default(), Some(Box::new(b)))
                .unwrap()
        })
        .collect::<Vec<_>>();
    let selected = options
        .iter()
        .position(|s| *s == m.get("continuation_style"));
    Group::new(&mut tree, v.clock, ids.clone(), selected);
    for (i, (id, s)) in ids.into_iter().zip(options).enumerate() {
        let Some(&k) = STYLES
            .iter()
            .find(|k| k.strip_prefix("choice.style.") == Some(s))
        else {
            continue;
        };
        let mut c = tree.get::<Choice>(id).unwrap().clone();
        if !live {
            c.set_ability(v.clock, Ability::Off);
        }
        let id = put(v, p, Style::default(), Spoken(c));
        named(v, k, id, live && Some(i) == selected);
        rows.styles.push((k, s.into()));
    }
    policy(v, p, f)
}
fn count(s: &str) -> Label {
    let c = Counter::custom(s);
    Label::new(
        c.label(),
        Role::Body,
        if c.over() {
            Token::Danger
        } else {
            Token::Secondary
        },
    )
}
pub fn count_key(key: Key) -> Key {
    if key == GLOBAL {
        "count.global"
    } else {
        "count.reason"
    }
}
pub fn recount(v: &mut View<'_>, key: Key, s: &str) {
    if let Some(id) = v.nodes.id(count_key(key)) {
        v.tree.change::<Label>(id, |label| {
            *label = count(s);
            Some(Change::Size)
        });
    }
}
struct HeldText(Editor);
impl Widget for HeldText {
    fn said(&self) -> car_ui::access::Said<'_> {
        use car_ui::access::{Edit, Ready, Value};
        let mut said = self.0.said();
        said.ready = Ready::No;
        said.value = Value::Text(self.0.value().into(), Edit::ReadOnly);
        said
    }
    fn widths(&self, m: &car_ui::layout::Measuring<'_>) -> car_ui::layout::Widths {
        self.0.widths(m)
    }
    fn height(&self, m: &car_ui::layout::Measuring<'_>, width: f32) -> f32 {
        self.0.height(m, width)
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        self.0.paint(p, r)
    }
}
fn area(v: &mut View<'_>, p: Id, key: Key, e: &Editor, enabled: bool) {
    let b = group(v, p, column(0.).pad(Edges::of(2., 0.)));
    let id = if enabled {
        put(v, b, Style::default(), e.clone())
    } else {
        put(v, b, Style::default(), HeldText(e.clone()))
    };
    named(v, key, id, enabled);
    let foot = group(v, p, row(0.).pad(pad(2., 0., 4.)));
    let id = put(v, foot, Style::default().grow(1), count(e.value()));
    v.nodes.name(count_key(key), id);
    let clear = if key == GLOBAL {
        "clear.global"
    } else {
        "clear.reason"
    };
    let button = action(v, foot, clear, "custom.clear", enabled);
    v.tree
        .set_style(button, Style::default().least(88., 34.).place(Place::End));
}
