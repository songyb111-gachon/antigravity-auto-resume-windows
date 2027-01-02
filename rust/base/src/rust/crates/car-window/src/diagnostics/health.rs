//! DashboardData.ApplySnapshot and the three independent Health reads.
use crate::{
    data::{Data, Read},
    display::{Words, items, number, object, text, yes},
    page::{Key, Label, View},
    pages::statistics::rows::{self, Group, Row},
};
use car_machine::json::{Map, Value};
use car_ui::{
    layout::{Edges, Style},
    theme::{Role, Token},
    tree::NodeId,
};

const KEYS: [Key; 12] = [
    "diag.version",
    "diag.watcher",
    "diag.last_check",
    "diag.engine",
    "diag.recovery",
    "diag.startup",
    "diag.update",
    "diag.memory_peak",
    "diag.memory_now",
    "diag.state_access",
    "diag.while_waiting",
    "diag.host_app",
];
const NOTES: [Key; 5] = [
    "diag.upgrade_pending",
    "diag.plugin_copy",
    "diag.state_shared_note",
    "diag.host_app_note",
    "diag.codex_note",
];
#[derive(Default, PartialEq, Debug, Clone)]
pub(super) struct Health {
    pub values: [String; 12],
    relay: bool,
    /// The word beside the version, where the edition has one.
    pub edition: Option<String>,
    pub notes: [String; 5],
}
fn codex(w: &Words<'_>, watcher: &Map) -> String {
    let Some(check) = object(watcher, "self_check") else {
        return String::new();
    };
    let mut lines = vec![];
    if let Some(cell) = object(check, "all_wait")
        && let Some(line) = car_surface::all_wait::line(
            w.locale,
            cell,
            w.data.now.max(number(watcher, "last_tick_at")) as i64,
        )
    {
        lines.push(line.joined());
    }
    if let Some(("recovery_blocked" | "detection_blocked", rule)) =
        text(check, "blocked").and_then(|s| s.split_once(':'))
        && (matches!(rule, "history_unreadable" | "engine_missing")
            || car_machine::domain::profiles::THIS
                .recovery_rules
                .contains(&rule))
        && car_surface::all_wait::shown_reason(rule)
    {
        let reason = w
            .data
            .lookup(w.locale, &format!("selfcheck.{rule}"))
            .unwrap_or_else(|| rule.to_owned());
        if !lines.iter().any(|line| line.ends_with(&reason)) {
            lines.push(reason);
        }
    }
    if let Some(error) = object(check, "unknown_error")
        && let Some(code) = text(error, "code")
    {
        lines.push(
            w.field("selfcheck.unknown_error", "code", code)
                .replace("{n}", &w.embed(number(error, "count") as i32)),
        )
    }
    if let Some(line) = object(check, "unknown_label")
        .and_then(|m| text(m, "text"))
        .filter(|s| !s.is_empty())
    {
        lines.push(line.to_owned())
    }
    if let Some(v) = text(check, "layout_untested") {
        lines.push(w.field("selfcheck.layout_untested", "version", v));
    }
    if let Some(v) = text(check, "updated_from")
        && let Some(word) = Some(car_brand::product_text!(updated_from_word, ""))
            .filter(|key| !key.is_empty())
            .or_else(|| {
                (!car_brand::names::lacks("engine")).then_some("selfcheck.unpaired_after_update")
            })
    {
        lines.push(w.field(word, "version", v));
    }
    lines.join("\r\n")
}
fn host(w: &Words<'_>, m: &Map) -> (String, String) {
    let part = |key| {
        let p = object(m, key);
        let state = p.and_then(|o| text(o, "state"));
        let name = p
            .and_then(|o| text(o, "app"))
            .filter(|a| !a.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| w.s("diag.host_app.another"));
        (state, name)
    };
    let (ws, watcher) = part("watcher");
    let (bs, bridge) = part("bridge");
    let (line, name) = match (ws, bs) {
        (Some("inside"), Some("inside")) if watcher == bridge => {
            (w.field("diag.host_app.both", "app", &watcher), watcher)
        }
        (Some("inside"), Some("inside")) => (
            format!(
                "{}\r\n{}",
                w.field("diag.host_app.watcher", "app", &watcher),
                w.field("diag.host_app.window", "app", bridge)
            ),
            watcher,
        ),
        (Some("inside"), _) => (w.field("diag.host_app.watcher", "app", &watcher), watcher),
        (_, Some("inside")) => (w.field("diag.host_app.window", "app", &bridge), bridge),
        (Some("not_running" | "outside"), Some("outside")) => {
            return (w.s("diag.no"), String::new());
        }
        _ => return (w.s("diag.unknown"), String::new()),
    };
    (line, w.field("diag.host_app_note", "app", name))
}
impl Health {
    pub fn read(
        &mut self,
        w: &Words<'_>,
        update: Option<&str>,
        reads: &crate::compat::Supplements,
    ) {
        let d = w.data;
        let empty = Map::new();
        let [
            version,
            watcher,
            last,
            engine,
            recovery,
            startup,
            updates,
            peak,
            now,
            access,
            waiting,
            host_app,
        ] = &mut self.values;
        let [upgrade, plugin, shared, inside, changed] = &mut self.notes;
        if let Some(s) = d.dashboard_status() {
            let status = s.as_map();
            let details = object(status, "watcher").unwrap_or(&empty);
            *version = format!("v{}", text(status, "version").unwrap_or_default());
            self.edition = text(status, "edition")
                .filter(|name| !matches!(*name, "" | "standard"))
                .map(|name| {
                    d.lookup(w.locale, &format!("edition.{name}"))
                        .unwrap_or_else(|| name.to_owned())
                });
            *watcher = w.watcher(status, details, true);
            *last = w.ago(number(details, "last_tick_at"));
            let state = text(details, "engine_state").unwrap_or("unknown");
            *engine = d
                .lookup(w.locale, &format!("engine.{state}"))
                .unwrap_or_else(|| state.to_owned());
            *recovery = w.recovery(status);
            let managed = items(status, "managed")
                .iter()
                .filter_map(|v| {
                    if let Value::Str(s) = v {
                        s.as_str()
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            if !managed.is_empty() {
                recovery.push_str(&format!(" ({})", managed.join(", ")))
            }
            *startup = w.s(if yes(status, "startup_enabled") {
                "diag.yes"
            } else {
                "diag.no"
            });
            let mib = |bytes: f64| w.field("diag.memory_mb", "n", (bytes / 1048576.).ceil() as u64);
            let current = number(details, "memory_now");
            let high = number(details, "memory_peak").max(current);
            *now = if current > 0. {
                mib(current)
            } else {
                String::new()
            };
            *peak = if high > 0. { mib(high) } else { "-".into() };
            *waiting = w.waiting_line(details, yes(status, "watcher_running"));
            *upgrade = if yes(status, "upgrade_pending") {
                w.s("diag.upgrade_pending")
            } else {
                String::new()
            };
            *changed = codex(w, details);
        } else {
            if version.is_empty() {
                *version = "-".to_owned()
            }
            *startup = "-".into();
            *peak = "-".into();
            now.clear();
            upgrade.clear();
            changed.clear();
            for value in [watcher, last, engine, recovery] {
                *value = if d.snapshot_wait || d.snapshot.is_some() {
                    "-".into()
                } else {
                    w.s("diag.unknown")
                }
            }
            waiting.clear();
        }
        let relay = d.dashboard_status().and_then(|s| w.relay(s.as_map()));
        self.relay = relay.is_some() || Words::keeps_relay();
        if let Some(value) = relay {
            *engine = value;
        } else if self.relay {
            *engine = w.s("diag.unknown");
        } else if car_brand::names::lacks("engine") {
            engine.clear();
        }
        if waiting.is_empty() {
            *waiting = "-".into()
        }
        *updates = if d.busy.managed {
            w.s("diag.update_managed")
        } else {
            update
                .map(str::to_owned)
                .unwrap_or_else(|| w.s("diag.update_unasked"))
        };
        *plugin = if let Some(m) = reads.get(d, Read::Plugin)
            && m.get("matches") == Some(&Value::Bool(false))
        {
            if let Some(reason) = text(m, "reason") {
                d.lookup(w.locale, &format!("diag.plugin_copy.{reason}"))
                    .unwrap_or_else(|| reason.to_owned())
            } else if !car_brand::names::lacks("engine")
                && let Some(copy @ ("standard" | "advanced")) = text(m, "copy")
            {
                w.s(&format!("diag.plugin_copy.{copy}"))
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let state = reads
            .get(d, Read::Access)
            .and_then(|m| text(m, "access"))
            .filter(|a| {
                matches!(*a, "owner_only" | "shared")
                    || (*a == "codex_sandbox" && !car_brand::names::lacks("engine"))
            })
            .unwrap_or("unknown");
        *access = w.s(&format!("diag.state_access.{state}"));
        *shared = if state == "shared" {
            w.s("diag.state_shared_note")
        } else {
            String::new()
        };
        (*host_app, *inside) =
            if d.loading(Read::Host) && !d.results.contains_key(&Read::Host) && host_app.is_empty()
            {
                (w.s("diag.state_access.unknown"), String::new())
            } else if d.loading(Read::Host) && !d.results.contains_key(&Read::Host) {
                (host_app.clone(), inside.clone())
            } else {
                host(w, reads.get(d, Read::Host).unwrap_or(&empty))
            };
    }
}
pub(super) struct Parts {
    facts: [Row; 12],
    notes: [(NodeId, NodeId); 5],
    snapshot: Group,
    update: Group,
}
impl Parts {
    pub fn build(v: &mut View<'_>, grid: NodeId) -> Self {
        let card = rows::card(v, grid, "diag.health");
        let snapshot = Group::default();
        let update = Group::default();
        let ready = Group::default();
        let facts = std::array::from_fn(|i| {
            let wait = match i {
                1..=5 | 7 | 10 => &snapshot,
                6 => &update,
                _ => &ready,
            };
            let key = if i == 3 && Words::keeps_relay() {
                "diag.relay"
            } else {
                KEYS[i]
            };
            Row::add(v, card, key, wait, 112.)
        });
        let notes = NOTES.map(|key| {
            let row = rows::group(v, card, rows::column(0.).pad(Edges::of(3., 0.)));
            let id = v
                .tree
                .add(
                    row,
                    Style::default().widest(360.),
                    Some(Box::new(Label::new("", Role::Body, Token::Accent))),
                )
                .unwrap();
            v.nodes.name(key, id);
            (row, id)
        });
        Self {
            facts,
            notes,
            snapshot,
            update,
        }
    }
    pub fn write(&self, v: &mut View<'_>, model: &Health, checking: bool) {
        rows::waiting(v, &self.snapshot, v.data.snapshot_wait);
        rows::waiting(v, &self.update, checking);
        let mut shown = vec![];
        let key = if model.relay { "diag.relay" } else { KEYS[3] };
        let name = v.word(key);
        v.tree
            .change::<Label>(self.facts[3].name, |label| label.set_text(&name));
        for (&fact, line) in self.facts.iter().zip(&model.values) {
            let visible = !line.is_empty();
            v.tree.show(fact.row, visible);
            if visible {
                shown.push(fact)
            }
            if fact.name == self.facts[0].name {
                fact.write_beside(v, line, model.edition.as_deref())
            } else {
                fact.write(v, line)
            }
        }
        Row::align(v, &shown);
        for (&(row, id), line) in self.notes.iter().zip(&model.notes) {
            v.tree.show(row, !line.is_empty());
            v.tree.change::<Label>(id, |l| l.set_text(line));
        }
    }
}
pub(super) fn stopped(d: &Data) -> bool {
    d.status
        .as_ref()
        .is_some_and(|s| s.as_map().get("watcher_running") == Some(&Value::Bool(false)))
}

#[test]
fn all_wait_diagnostics_show_the_reason_without_repeating_the_detection_word() {
    let data = Data::new();
    let w = Words {
        locale: "en",
        data: &data,
    };
    let Value::Object(details)=&car_machine::json::from_str(r#"{"self_check":{"blocked":"detection_blocked:history_unreadable","all_wait":{"cause":"history_unreadable","since":1,"count":0}},"last_tick_at":61}"#).unwrap() else{panic!()};
    let line = codex(&w, details);
    assert!(line.contains(&w.s("activity.attention")));
    assert_eq!(
        line.matches(&w.s("selfcheck.history_unreadable")).count(),
        1
    );
}

#[test]
fn product_contract_relay_finding() {
    if !car_machine::domain::profiles::THIS
        .recovery_rules
        .contains(&"relay_refuses")
    {
        return;
    }
    let data = Data::new();
    let words = Words {
        locale: "en",
        data: &data,
    };
    let Value::Object(ref watcher) = car_machine::json::from_str(
        r#"{"self_check":{"blocked":"recovery_blocked:relay_refuses"}}"#,
    )
    .unwrap() else {
        panic!()
    };
    assert!(!codex(&words, watcher).is_empty());
}

#[test]
fn card_boundary_update_notice() {
    let data = Data::new();
    let w = Words {
        locale: "en",
        data: &data,
    };
    let watcher = car_machine::json::from_str(r#"{"self_check":{"updated_from":"1.2.3"}}"#)
        .unwrap()
        .into_object()
        .unwrap();
    let key = car_brand::product_text!(updated_from_word, "selfcheck.unpaired_after_update");
    assert_eq!(codex(&w, &watcher), w.field(key, "version", "1.2.3"));
}

#[test]
fn card_boundary_relay_before_any_reading() {
    let keeps = matches!(car_brand::product_text!(relay, ""), "yes");
    for waiting in [true, false] {
        let mut data = Data::new();
        data.snapshot_wait = waiting;
        let mut health = Health::default();
        let w = Words {
            locale: "en",
            data: &data,
        };
        health.read(&w, None, &Default::default());
        assert_eq!(health.relay, keeps);
        if keeps {
            assert_eq!(health.values[3], w.s("diag.unknown"));
        }
    }
}
