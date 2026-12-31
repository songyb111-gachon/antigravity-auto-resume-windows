//! The common card, editor row and notice hierarchy in SettingsPage.EditorSteps.
use super::*;
use car_ui::{
    access::{Role as SpokenRole, Said},
    controls::{
        check::Check,
        number::Number,
        switch::Switch,
        tab::{Stand, Tab},
    },
};
use std::collections::HashMap;

pub const NAV: [Key; 5] = [
    "section.general",
    "section.recovery",
    "section.continuation",
    "section.appearance",
    "section.advanced",
];
pub const STAY: Key = "setting.notices_stay";
// The shell uses static keys for reopen and focus. Keep a set of free slots for
// fields added by describe without interning untrusted names for process life.
const EXTRA: [Key; 16] = [
    "extra.0", "extra.1", "extra.2", "extra.3", "extra.4", "extra.5", "extra.6", "extra.7",
    "extra.8", "extra.9", "extra.10", "extra.11", "extra.12", "extra.13", "extra.14", "extra.15",
];
fn key(name: &str) -> Option<Key> {
    macro_rules! keys { ($($s:literal),*)=>{match name{$($s=>Some(concat!("setting.",$s)),)*_=>None}} }
    keys!(
        "max_recovery_attempts",
        "max_no_progress",
        "max_chain_continuations",
        "retry_timing",
        "notifications",
        "show_tray",
        "notification_card",
        "theme",
        "panel_theme",
        "design",
        "reduce_motion",
        "allow_agent_created_threads",
        "recover_usage_limit",
        "recover_network_transient",
        "recover_timeout",
        "recover_rate_limit_transient",
        "recover_server_5xx",
        "recover_stream_interrupted",
        "notify_interruption",
        "notify_starting",
        "notify_result",
        "notify_stopped",
        "notify_needs_you",
        "notify_needs_you_invalid",
        "notify_needs_you_policy",
        "notify_needs_you_auth",
        "notify_needs_you_failure",
        "stall_after",
        "needs_you_sound",
        "interface_language",
        "quiet_hours_start",
        "quiet_hours_end",
        "quiet_hours_days",
        "default_tier",
        "objection_minutes",
        "observe_only",
        "new_conversation_policy",
        "project_policy",
        "retry_wait_1",
        "retry_wait_2",
        "retry_wait_3",
        "retry_wait_4",
        "retry_wait_5",
        "retry_jitter",
        "chain_time_ceiling",
        "task_changed_guard",
        "context_guard",
        "ask_after_sleep_minutes",
        "wait_for_network",
        "keep_awake",
        "keep_awake_hours",
        "memory_guard",
        "memory_guard_limit",
        "status_file",
        "notices_stay",
        "start_with_codex",
        "continuation_language",
        "custom_message_mode"
    )
}

pub fn column(gap: f32) -> Style {
    Style::of(Kind::Column {
        gap,
        place: Place::Fill,
    })
}
pub fn row(gap: f32) -> Style {
    Style::of(Kind::Row {
        gap,
        place: Place::Centre,
    })
}
pub fn pad(start: f32, top: f32, bottom: f32) -> Edges {
    Edges {
        start,
        top,
        bottom,
        end: 0.,
    }
}
pub fn group(v: &mut View<'_>, parent: Id, style: Style) -> Id {
    v.tree.add(parent, style, None).unwrap()
}
pub fn put(v: &mut View<'_>, parent: Id, style: Style, widget: impl Widget) -> Id {
    v.tree.add(parent, style, Some(Box::new(widget))).unwrap()
}
pub fn label(v: &mut View<'_>, parent: Id, content: String, role: Role, token: Token) -> Id {
    put(
        v,
        parent,
        Style::default(),
        Label::new(content, role, token),
    )
}
pub fn line(v: &mut View<'_>, parent: Id, content: String, ink: Token) -> Id {
    let block = group(v, parent, column(0.).pad(pad(0., 2., 8.)).widest(600.));
    label(v, block, content, Role::Body, ink)
}
pub fn help(v: &mut View<'_>, p: Id, k: &str) {
    let words = v.word(k);
    if !words.is_empty() {
        line(v, p, words, Token::Secondary);
    }
}
pub fn card(v: &mut View<'_>, p: Id, title: Key) -> Id {
    let id = put(
        v,
        p,
        column(0.).pad(Edges::of(16., 18.)),
        crate::header::Card,
    );
    v.nodes.name(
        if title == "choice.style.custom" {
            "custom.card"
        } else {
            title
        },
        id,
    );
    label(v, id, v.word(title), Role::Title, Token::Ink);
    group(v, id, Style::default().least(0., 10.));
    id
}
pub fn caption(v: &mut View<'_>, p: Id, k: &str) {
    let b = group(v, p, column(0.).pad(pad(0., 10., 4.)));
    label(v, b, v.word(k), Role::Heading, Token::Ink);
}
pub fn action(v: &mut View<'_>, p: Id, key: Key, word: &str, enabled: bool) -> Id {
    let id = v.button(p, key, &v.word(word), Weight::Plain);
    v.free(id, enabled);
    if !enabled {
        v.nodes.stops.retain(|&i| i != id)
    }
    id
}
pub fn named(v: &mut View<'_>, key: Key, id: Id, enabled: bool) {
    if key == STAY {
        v.nodes.named.push((key, id))
    } else {
        v.nodes.name(key, id)
    }
    if enabled {
        v.nodes.stops.push(id)
    }
}
pub fn check(
    v: &mut View<'_>,
    p: Id,
    key: Key,
    content: String,
    on: bool,
    boxed: bool,
    live: bool,
) -> Id {
    let style = Style::default().place(Place::Start);
    let ability = if live { Ability::Ready } else { Ability::Off };
    let id = if boxed {
        let mut c = Check::new(content, on);
        c.set_ability(v.clock, ability);
        put(v, p, style, Spoken(c))
    } else {
        let mut c = Switch::new(content, on);
        c.set_ability(v.clock, ability);
        put(v, p, style, Spoken(c))
    };
    named(v, key, id, live);
    id
}
const NAV_START: f32 = 14.;
const NAV_WIDTH: f32 = 244.;
struct Nav(String);
impl Widget for Nav {
    fn said(&self) -> Said<'_> {
        Said::new(SpokenRole::Tabs, &self.0)
    }
}
pub fn frame(v: &mut View<'_>, current: &str) -> Id {
    // BuildColumns gives NavStart to the rail. PageRoom is inside the
    // scrolling column. The two insets are deliberately different.
    v.tree.set_style(
        v.host,
        Style::of(Kind::PageColumns {
            start: NAV_START,
            rail: NAV_WIDTH,
        }),
    );
    let rail = group(v, v.host, Style::of(Kind::Page).pad(pad(0., 2., 0.)));
    v.nodes.name("settings.sections", rail);
    let nav = put(v, rail, column(2.), Nav(v.word("nav.settings")));
    for (key, name) in NAV.into_iter().zip(SECTIONS) {
        let mut tab = Tab::new(v.word(&format!("group.{name}")), Stand::Column);
        tab.set_chosen(v.clock, current == name);
        let id = put(v, nav, Style::default().place(Place::Start), Spoken(tab));
        named(v, key, id, true);
    }
    let scale = v.room.scale;
    let top = ((10. * scale).round_ties_even() - (4. * scale).round_ties_even()) / scale;
    let page = group(
        v,
        v.host,
        Style::of(Kind::Page).pad(Edges {
            start: 16.,
            top,
            end: 17.,
            bottom: 17.,
        }),
    );
    v.nodes.scroll = Some(page);
    v.nodes.name("settings.scroll", page);
    page
}
pub fn editor_row(v: &mut View<'_>, p: Id, title: &str, indent: f32) -> Id {
    let b = group(v, p, row(12.).pad(pad(indent, 6., 6.)));
    put(
        v,
        b,
        Style::default().grow(1),
        Label::new(title, Role::Body, Token::Ink),
    );
    // NewRow reserves editorHeight + Px(2) before centring the label.
    // The editor itself stays at the top of that space.
    group(v, b, column(0.).pad(pad(0., 0., 2.)).place(Place::Start))
}
#[derive(Default)]
pub struct Rows {
    pub stays: HashMap<Id, String>,
    pub names: HashMap<Key, String>,
    pub combos: HashMap<Key, Vec<String>>,
    pub styles: Vec<(Key, String)>,
    pub layer: dropdown::Layer,
    pub body: Option<Id>,
}
impl Rows {
    pub fn clear(&mut self, v: &mut View<'_>) {
        if let Some(id) = self.body {
            v.tree.remove(id)
        }
        Self::sweep(v);
        let layer = self.layer.clone();
        layer.clear();
        *self = Self {
            layer,
            ..Self::default()
        }
    }
    /// Lets go of what is no longer in the tree.
    pub fn sweep(v: &mut View<'_>) {
        v.nodes.named.retain(|(_, id)| v.tree.holds(*id));
        v.nodes.stops.retain(|&id| v.tree.holds(id));
        v.nodes.buttons.retain(|&id| v.tree.holds(id));
        v.nodes.tips.retain(|id, _| v.tree.holds(*id));
    }
    pub fn combo(&mut self, v: &mut View<'_>, p: Id, key: Key, pick: dropdown::Pick) {
        let (id, values) = dropdown::add(v.tree, p, v.measure, v.locale, pick);
        let enabled = v.tree.get::<dropdown::Field>(id).unwrap().ready();
        self.combos.insert(key, values);
        named(v, key, id, enabled);
    }
    pub fn field(&mut self, v: &mut View<'_>, p: Id, m: &Model, n: &str) {
        if car_brand::names::lacks("engine")
            && matches!(
                n,
                "codex_exe" | "allow_agent_created_threads" | "start_with_codex"
            )
        {
            return;
        }
        let Some(f) = m.field(n) else { return };
        let Some(k) = key(n).or_else(|| {
            EXTRA
                .iter()
                .find(|k| !self.names.contains_key(**k))
                .copied()
        }) else {
            return;
        };
        self.names.insert(k, n.into());
        let w = words(v);
        let title = field_name(&w, n);
        let live = m.allowed(n);
        let notify = text(f, "group") == Some("notifications");
        let indent: f32 = if notify && needs_you(n) { 49. } else { 0. };
        if n == "notices_stay" {
            let head = group(v, p, column(0.).pad(pad(0., 10., 2.)));
            label(v, head, title, Role::Label, Token::Ink);
            let selected = list(&m.values, n);
            for id in list(f, "kinds") {
                let b = group(v, p, column(0.).pad(pad(21., 2., 2.)));
                let name = object(f, "labels")
                    .and_then(|l| text(l, id))
                    .map(str::to_owned)
                    .or_else(|| {
                        v.data.lookup(
                            v.locale,
                            object(f, "keys").and_then(|l| text(l, id)).unwrap_or(id),
                        )
                    })
                    .unwrap_or_else(|| id.into());
                let node = check(v, b, STAY, name, selected.contains(&id), true, live);
                v.tree.belongs(node, id);
                self.stays.insert(node, id.to_owned());
            }
        } else if text(f, "type") == Some("boolean") {
            let margin = if yes(f, "master") {
                pad(0., 2., 6.)
            } else if notify {
                pad(indent.max(21.), 2., 2.)
            } else {
                pad(0., 3., 3.)
            };
            let b = group(v, p, column(0.).pad(margin));
            check(
                v,
                b,
                k,
                title,
                m.on(n),
                n.starts_with("notify_") || n.starts_with("recover_"),
                live,
            );
        } else if text(f, "type") == Some("integer") {
            let row = editor_row(v, p, &title, 0.);
            let mut spin = Number::new(title, number(&m.values, n) as i64, bounds(f))
                .validate_on_save(car_machine::pytext::decimal_value);
            if let Some(value) = m.values.get(n) {
                spin.editor().load(&match value {
                    Value::Int(n) => n.to_string(),
                    _ => m.get(n).to_owned(),
                });
            }
            if !live {
                spin.set_ability(v.clock, Ability::Off);
            }
            let id = put(v, row, Style::default(), spin);
            named(v, k, id, live);
        } else {
            let mut options = list(f, "choices")
                .into_iter()
                .map(|s| (s.into(), m.label(&w, n, s)))
                .collect::<Vec<_>>();
            if object(f, "custom").is_some() {
                if let Some(prev) = m.previous.get(n) {
                    options.push((prev.clone(), m.label(&w, n, prev)))
                }
                options.push((own::CUSTOM.into(), w.s("choice.custom_value")));
            }
            let host = if n == "interface_language" {
                group(v, p, column(0.).pad(pad(0., 0., 6.)))
            } else {
                editor_row(v, p, &title, indent)
            };
            let width = matches!(
                n,
                "interface_language" | "continuation_language" | "custom_message_mode"
            )
            .then_some(300.);
            self.combo(
                v,
                host,
                k,
                dropdown::Pick {
                    title,
                    options,
                    selected: m.get(n),
                    live,
                    width,
                },
            );
        }
        policy(v, p, f);
        if matches!(
            n,
            "interface_language"
                | "continuation_language"
                | "reduce_motion"
                | "notification_card"
                | "start_with_codex"
                | "needs_you_sound"
                | "wait_for_network"
                | "status_file"
                | "observe_only"
                | "theme"
                | "panel_theme"
                | "design"
                | "quiet_hours_days"
                | "default_tier"
                | "new_conversation_policy"
                | "project_policy"
                | "allow_agent_created_threads"
                | "retry_wait_5"
                | "chain_time_ceiling"
                | "task_changed_guard"
                | "ask_after_sleep_minutes"
                | "keep_awake_hours"
                | "memory_guard_limit"
                | "context_guard"
                | "notices_stay"
        ) {
            help(v, p, &format!("help.{n}"));
        }
    }
    pub fn fields(&mut self, v: &mut View<'_>, p: Id, m: &Model, group: &str) {
        for (n, f) in m.fields() {
            if n != "notices_stay" && text(f, "group") == Some(group) {
                self.field(v, p, m, n)
            }
        }
    }
}
pub fn policy(v: &mut View<'_>, p: Id, f: &Map) {
    if limited(f) {
        line(
            v,
            p,
            words(v).field("settings.managed_ceiling", "n", bounds(f).most),
            Token::Secondary,
        );
    } else if held(f) {
        help(v, p, "settings.managed")
    }
}
