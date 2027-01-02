//! DashboardActions.ActivityWord, Headline and HeroFacts.
use crate::data::Data;
use car_machine::{
    json::{Str, Value},
    lax::{Lax, Number},
};
use car_surface::wire::{Part, PendingRow, StatusSnapshot};
use car_ui::light::State;
use car_words::l10n;

pub fn word(locale: &str, key: &str) -> String {
    l10n::text(key, locale, &[]).unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hero {
    pub headline: String,
    pub detail: String,
    pub light: State,
    pub version: String,
    pub edition: Option<String>,
}

fn overlay(row: &PendingRow, key: &str) -> bool {
    if !car_surface::popup::model::shown_overlay(key) {
        return false;
    }
    matches!(row.record().field("overlays"),Value::Array(a) if a.iter().any(|v|matches!(v,Value::Str(s) if s.as_str()==Some(key))))
}
fn cause(status: &StatusSnapshot, rows: &[PendingRow]) -> Option<&'static str> {
    if matches!(status.upgrade_pending(), Lax::Typed(true)) {
        return Some("diag.upgrade_pending");
    }
    if let Some(w) = status.watcher() {
        if matches!(w.ticking(), Lax::Typed(Some(false))) {
            return Some("status.not_responding");
        }
        if matches!(status.enabled(), Lax::Typed(true))
            && matches!(w.self_check(),Some(Value::Object(check)) if matches!(check.get("all_wait"),Some(Value::Object(_))))
        {
            return Some("activity.attention");
        }
        if car_brand::names::has_compatibility_gate() {
            match w.engine_state().and_then(Str::as_str) {
                Some("incompatible") => return Some("overlay.compatibility_blocked"),
                Some("failed_here") => return Some("overlay.compatibility_failed_here"),
                _ => {}
            }
        }
        if let Some(Value::Object(check)) = w.self_check()
            && let Some(Value::Str(block)) = check.get("blocked")
            && block.as_str().is_some_and(|b| {
                b.starts_with("recovery_blocked:") || b.starts_with("detection_blocked:")
            })
        {
            return Some("overlay.codex_changed");
        }
    }
    for row in rows {
        for key in [
            "overlay.compatibility_blocked",
            "overlay.compatibility_failed_here",
            "overlay.watcher_not_ticking",
            "overlay.app_server_unmatched",
            "overlay.codex_changed",
        ] {
            if overlay(row, &key[8..]) {
                return Some(if key == "overlay.watcher_not_ticking" {
                    "status.not_responding"
                } else {
                    key
                });
            }
        }
    }
    rows.iter()
        .any(|r| overlay(r, "held"))
        .then_some("popup.held")
}

fn moving(key: &str) -> bool {
    matches!(
        key,
        "submission_claimed" | "submitted" | "withdrawing" | "turn_running" | "turn_finishing"
    )
}
fn activity(status: &StatusSnapshot, rows: &[PendingRow], count: i64, now: f64) -> State {
    if status.codes().is_some_and(|codes| {
        codes.iter().any(|(key, v)| {
            key.as_str().is_some_and(moving)
                && match v {
                    Value::Int(n) => n.as_i64().unwrap_or_default() > 0,
                    Value::Float(n) => *n > 0.,
                    _ => false,
                }
        })
    }) || rows
        .iter()
        .any(|r| r.code().and_then(Str::as_str).is_some_and(moving))
    {
        return State::Recovering;
    }
    if rows.iter().any(|r| match r.eligible_at() {
        Lax::Typed(Some(Number::Int(n))) => n.as_i64().is_some_and(|v| v as f64 <= now),
        Lax::Typed(Some(Number::Float(n))) => n <= now,
        _ => false,
    }) {
        State::Checking
    } else if count > 0 || !rows.is_empty() {
        State::Waiting
    } else {
        State::Monitoring
    }
}

/// DashboardActions.BusyLight: the light while the window is at work. One that is true whatever it does stays.
pub(crate) fn working(light: State) -> State {
    match light {
        State::Idle | State::Attention => light,
        _ => State::Checking,
    }
}

pub fn release(version: &str) -> &str {
    version
        .split_once('-')
        .filter(|(s, _)| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .map_or(version, |(s, _)| s)
}

/// DashboardActions.TrayActivity differs from the header. A card read
/// never changes it, and an unseen failure has priority until activation.
pub fn taskbar(data: &Data, now: f64) -> State {
    use crate::data::Counts;
    let (status, pending) = if let Some(dash) = &data.snapshot {
        let Part::Got(s) = &dash.status else {
            return State::Idle;
        };
        (
            s,
            match &dash.pending {
                Part::Got(rows) => Some(rows.as_slice()),
                _ => None,
            },
        )
    } else if let Some(s) = &data.status {
        (s, None)
    } else {
        return State::Idle;
    };
    if !matches!(status.watcher_running(), Lax::Typed(Some(true))) {
        return State::Idle;
    }
    if !data.active && data.unseen.0 {
        return State::Failed;
    }
    let rows = pending.unwrap_or_default();
    if (!data.active && data.unseen.1)
        || cause(status, rows).is_some()
        || rows.iter().any(|r| overlay(r, "engine_unavailable"))
    {
        return State::Attention;
    }
    if matches!(
        status.as_map().get("enabled"),
        Some(Value::Null | Value::Bool(false))
    ) {
        return State::Paused;
    }
    let mut counts = Counts::read(rows);
    if pending.is_none()
        && let Some(codes) = status.codes()
    {
        for (code, n) in codes {
            let positive = match n {
                Value::Int(v) => v.as_i64().is_some_and(|n| n > 0),
                Value::Float(v) => *v > 0.,
                _ => false,
            };
            if positive {
                if !Counts::is_waiting(code.as_str()) {
                    return State::Recovering;
                }
                counts.waiting += 1;
            }
        }
    }
    // The hero covers every handoff in progress. Only Overview counts running turns.
    if rows.len() > counts.waiting {
        State::Recovering
    } else if counts.next.is_some_and(|t| t <= now) {
        State::Checking
    } else if counts.waiting > 0 {
        State::Waiting
    } else {
        State::Monitoring
    }
}

impl Hero {
    pub fn read(locale: &str, data: &Data, now: f64) -> Self {
        let mut hero = Self::status(locale, data, now);
        if data.busy.waiting() || data.busy.reading_card() {
            hero.light = working(hero.light);
        }
        if data.start_hold {
            hero.headline = data.word(locale, "start.working");
            hero.detail = data.word(locale, "start.waiting");
            hero.light = State::Checking;
        } else if let Some(key) = data.start_detail {
            hero.detail = data.word(locale, key);
        }
        hero
    }
    pub(crate) fn status(locale: &str, data: &Data, now: f64) -> Self {
        let text = |key: &str| data.word(locale, key);
        let Some(status) = data
            .status
            .as_ref()
            .filter(|_| data.settings_error.is_none())
        else {
            let (head, detail) = if let Some(reason) = &data.settings_error {
                ("settings.load_failed", reason.clone())
            } else if data.snapshot_wait && !data.separate_status {
                ("status.loading", String::new())
            } else {
                ("status.unavailable", text("status.unavailable_detail"))
            };
            return Self {
                headline: text(head),
                detail,
                light: State::Idle,
                version: String::new(),
                edition: None,
            };
        };
        let rows = match data.snapshot.as_ref().map(|d| &d.pending) {
            Some(Part::Got(rows)) if !data.separate_status => rows.as_slice(),
            _ => &[],
        };
        let running = status.watcher_running();
        let known = matches!(running, Lax::Typed(Some(true)))
            && !rows.iter().any(|r| overlay(r, "engine_unavailable"));
        let enabled = matches!(status.enabled(), Lax::Typed(true));
        let count = match status.pending() {
            Lax::Typed(n) => n,
            _ => 0,
        };
        let head = if matches!(running, Lax::Typed(None)) {
            "status.unknown"
        } else if !known {
            "status.not_running"
        } else if enabled {
            "status.watching"
        } else {
            "status.paused"
        };
        let (light, recovery) = if !known {
            (State::Idle, "status.recovery_idle")
        } else if let Some(key) = cause(status, rows) {
            (State::Attention, key)
        } else if !enabled {
            (State::Paused, "status.recovery_paused")
        } else {
            (activity(status, rows, count, now), "status.recovery_on")
        };
        let wait = if recovery == "activity.attention" {
            status.watcher().and_then(|w| {
                let Value::Object(check) = w.self_check()? else {
                    return None;
                };
                let Value::Object(cell) = check.get("all_wait")? else {
                    return None;
                };
                car_surface::all_wait::line(locale, cell, now as i64)
            })
        } else {
            None
        };
        let pending = match count {
            0 => text("status.pending_none"),
            1 => text("status.pending_one"),
            n => {
                text("status.pending_many").replace("{n}", &l10n::embedded(&Value::from(n), locale))
            }
        };
        let edition = status
            .edition()
            .and_then(Str::as_str)
            .filter(|s| !s.is_empty() && *s != "standard")
            .map(|s| text(&format!("edition.{s}")));
        Self {
            headline: wait
                .as_ref()
                .map_or_else(|| text(head), |w| w.summary.clone()),
            detail: wait.map_or_else(
                || format!("{}   ·   {pending}", text(recovery)),
                |w| w.reason,
            ),
            light,
            version: release(status.version().and_then(Str::as_str).unwrap_or("")).into(),
            edition,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Read;
    use car_machine::json;
    use car_surface::wire::Reply;
    fn show(status: &str, pending: &str, busy: bool) -> Hero {
        let mut d = Data::new();
        let text = format!(
            r#"{{"ok":true,"status":{status},"pending":{pending},"history":[],"week":{{}}}}"#
        );
        d.complete(
            Read::Dashboard,
            Ok(Reply::read(json::from_str(&text).unwrap()).unwrap()),
            0,
        );
        d.busy.change(true, busy);
        Hero::read("en", &d, 100.)
    }
    #[test]
    fn all_wait_is_attention_with_a_reason_even_without_pending_rows() {
        let h = show(
            r#"{"watcher_running":true,"enabled":true,"watcher":{"self_check":{"all_wait":{"cause":"history_unreadable","count":0,"since":40}}}}"#,
            "[]",
            false,
        );
        assert_eq!(h.light, State::Attention);
        assert!(h.headline.contains(&word("en", "activity.attention")));
        assert!(
            h.detail
                .contains(&word("en", "selfcheck.history_unreadable"))
        );
    }

    #[test]
    fn paused_ignores_the_last_wait() {
        let status = r#"{"watcher_running":true,"enabled":false,"watcher":{"self_check":{"all_wait":{"cause":"history_unreadable","count":1,"since":40}}}}"#;
        let h = show(status, "[]", false);
        assert_eq!(h.light, State::Paused);
        assert_eq!(h.headline, word("en", "status.paused"));
        assert!(h.detail.contains(&word("en", "status.recovery_paused")));
        let mut data = Data::new();
        let reply = format!(r#"{{"ok":true,"status":{status}}}"#);
        data.complete(
            Read::Status,
            Ok(Reply::read(json::from_str(&reply).unwrap()).unwrap()),
            0,
        );
        assert_eq!(taskbar(&data, 1.), State::Paused);
    }

    #[test]
    fn taskbar_uses_the_unseen_flags_and_never_the_busy_override() {
        let mut data = Data::new();
        let text = r#"{"ok":true,"status":{"watcher_running":true,"enabled":true,"failure_unseen":true,"codes":{"scheduled":2}}}"#;
        data.complete(
            Read::Status,
            Ok(Reply::read(json::from_str(text).unwrap()).unwrap()),
            0,
        );
        data.busy.change(true, true);
        assert_eq!(taskbar(&data, 1.), State::Failed);
        data.unseen = (false, true);
        assert_eq!(taskbar(&data, 1.), State::Attention);
        data.active = true;
        assert_eq!(taskbar(&data, 1.), State::Waiting);
        let text = r#"{"ok":true,"status":{"watcher_running":true},"pending":[{"code":"scheduled","eligible_at":11}],"history":[],"week":{}}"#;
        data.complete(
            Read::Dashboard,
            Ok(Reply::read(json::from_str(text).unwrap()).unwrap()),
            0,
        );
        assert_eq!(taskbar(&data, 10.), State::Waiting);
        assert_eq!(taskbar(&data, 11.), State::Checking);
    }

    #[test]
    fn card_boundary_waiting_overlays_correct_the_light() {
        let on = r#"{"watcher_running":true,"enabled":true}"#;
        for (key, light) in [
            ("engine_unavailable", State::Idle),
            ("app_server_unmatched", State::Attention),
        ] {
            let rows =
                format!(r#"[{{"code":"scheduled","eligible_at":110,"overlays":["{key}"]}}]"#);
            let shown = !car_brand::names::lacks("engine")
                || car_brand::product_text!(reasons, "")
                    .split_whitespace()
                    .any(|k| k == key);
            assert_eq!(
                show(on, &rows, false).light,
                if shown { light } else { State::Waiting }
            );
        }
    }

    #[test]
    fn light_and_words_follow_the_same_answer() {
        let on = r#"{"watcher_running":true,"enabled":true,"pending":2,"version":"0.6.29-beta.1","edition":"standard"}"#;
        let waiting = show(on, r#"[{"code":"scheduled","eligible_at":110}]"#, false);
        assert_eq!(waiting.version, "0.6.29");
        assert_eq!(waiting.edition, None);
        assert_eq!(waiting.light, State::Waiting);
        assert!(waiting.detail.contains('2'));
        assert_eq!(show(on, "[]", true).light, State::Checking);
        assert_eq!(
            show(on, r#"[{"code":"turn_running"}]"#, false).light,
            State::Recovering
        );
        assert_eq!(
            show(on, r#"[{"overlays":["held"]}]"#, true).light,
            State::Attention
        );
        assert_eq!(
            show(on, r#"[{"overlays":["engine_unavailable"]}]"#, true).light,
            State::Idle
        );
        assert_eq!(
            show(r#"{"watcher_running":true,"enabled":false}"#, "[]", false).light,
            State::Paused
        );
        assert_eq!(
            show(r#"{"watcher_running":true,"enabled":true}"#, "[]", false).light,
            State::Monitoring
        );
        assert_eq!(
            show("{}", "[]", true).headline,
            word("en", "status.unknown")
        );
    }
}

#[cfg(test)]
mod priority {
    use super::*;
    use crate::data::Read;
    use car_machine::json;
    use car_surface::wire::Reply;
    #[test]
    fn attention_precedes_pause_and_work_and_idle_precedes_attention() {
        for (extra, overlays, cause) in [
            (
                r#""upgrade_pending":true,"watcher":{"ticking":false}"#,
                "held",
                "diag.upgrade_pending",
            ),
            (
                r#""watcher":{"ticking":false,"engine_state":"incompatible"}"#,
                "held",
                "status.not_responding",
            ),
            (
                r#""watcher":{"engine_state":"incompatible"}"#,
                "codex_changed",
                "overlay.compatibility_blocked",
            ),
            (
                r#""watcher":{"engine_state":"failed_here"}"#,
                "held",
                "overlay.compatibility_failed_here",
            ),
            (
                r#""watcher":{"self_check":{"blocked":"recovery_blocked:usage_protocol"}}"#,
                "held",
                "overlay.codex_changed",
            ),
            (
                r#""watcher":{"self_check":{"blocked":"detection_blocked:history_unreadable"}}"#,
                "held",
                "overlay.codex_changed",
            ),
            (
                r#""watcher":{}"#,
                "app_server_unmatched",
                "overlay.app_server_unmatched",
            ),
            (
                r#""watcher":{}"#,
                "watcher_not_ticking",
                "status.not_responding",
            ),
            (r#""watcher":{}"#, "held", "popup.held"),
            (
                r#""watcher":{}"#,
                "engine_unavailable",
                "status.recovery_idle",
            ),
        ] {
            let s = format!(
                r#"{{"ok":true,"status":{{"watcher_running":true,"enabled":false,"pending":1,{extra}}},"pending":[{{"code":"waiting_usage","overlays":["held","{overlays}"]}}],"history":[],"week":{{}}}}"#
            );
            let mut data = Data::new();
            data.complete(
                Read::Dashboard,
                Ok(Reply::read(json::from_str(&s).unwrap()).unwrap()),
                0,
            );
            assert_eq!(data.counts().unwrap().waiting, 1);
            let idle = overlays == "engine_unavailable";
            for busy in [false, true] {
                data.busy.change(false, busy);
                let h = Hero::read("en", &data, 5.);
                assert_eq!(h.light, if idle { State::Idle } else { State::Attention });
                assert_eq!(
                    h.headline,
                    word(
                        "en",
                        if idle {
                            "status.not_running"
                        } else {
                            "status.paused"
                        }
                    )
                );
                assert_eq!(
                    h.detail,
                    format!(
                        "{}   ·   {}",
                        word("en", cause),
                        word("en", "status.pending_one")
                    )
                );
            }
        }
    }
}

#[cfg(not(car_product_file))]
#[test]
fn all_released_light_vectors_and_each_catalog_headline() {
    use crate::display::{items, number, text, yes};
    use car_machine::json::{self, Map};
    use car_surface::wire::Reply;
    let table = json::from_slice(include_bytes!(
        "../../../../../tests/data/light_states.json"
    ))
    .unwrap()
    .into_object()
    .unwrap();
    // test_light_parity checks the same causes against the panel in both languages.
    let causes = json::from_slice(include_bytes!(
        "../../../../../tests/data/light_causes.json"
    ))
    .unwrap()
    .into_object()
    .unwrap();
    let now = number(&table, "now");
    let vectors = items(&table, "vectors");
    assert!(!vectors.is_empty());
    for vector in vectors {
        let Value::Object(v) = vector else { panic!() };
        let name = text(v, "name").unwrap();
        let mut data = Data::new();
        let status = &v["status"];
        if status != &Value::Null {
            let mut map = Map::new();
            map.insert("ok".into(), true.into());
            map.insert("status".into(), status.clone());
            if v["rows"] == Value::Null {
                map.insert("pending_error".into(), "unavailable".into());
            } else {
                map.insert("pending".into(), v["rows"].clone());
            }
            map.insert("history".into(), Value::Array(vec![]));
            map.insert("week".into(), Value::Object(Map::new()));
            data.complete(
                crate::data::Read::Dashboard,
                Ok(Reply::read(Value::Object(map)).unwrap()),
                0,
            );
            assert!(data.snapshot.is_some(), "{name}");
        }
        let light = text(v, "light").unwrap();
        let word_state = text(v, "word").unwrap();
        if let Some(tray) = text(v, "taskbar") {
            assert_eq!(taskbar(&data, now).name(), tray, "{name}")
        }
        for &locale in l10n::LOCALES {
            let h = Hero::read(locale, &data, now);
            assert_eq!(h.light.name(), light, "{name}");
            assert_eq!(
                if h.light == State::Idle {
                    "attention"
                } else {
                    h.light.name()
                },
                word_state,
                "{name}"
            );
            let Value::Object(status) = status else {
                continue;
            };
            let key = if matches!(status.get("watcher_running"), None | Some(Value::Null)) {
                "status.unknown"
            } else if light == "idle" {
                "status.not_running"
            } else if yes(status, "enabled") {
                "status.watching"
            } else {
                "status.paused"
            };
            assert_eq!(h.headline, word(locale, key), "{locale} {name}");
            let (why, pending) = h.detail.split_once("   ·   ").unwrap();
            assert!(!why.is_empty() && !pending.is_empty(), "{locale} {name}");
            if matches!(locale, "en" | "ko") {
                let count = number(status, "pending") as i64;
                let expected = match count {
                    0 => word(locale, "status.pending_none"),
                    1 => word(locale, "status.pending_one"),
                    _ => word(locale, "status.pending_many").replace("{n}", &count.to_string()),
                };
                assert_eq!(pending, expected, "{locale} {name}");
                let cause = match light {
                    "idle" => "status.recovery_idle",
                    "attention" => text(&causes, name).unwrap(),
                    _ if yes(status, "enabled") => "status.recovery_on",
                    _ => "status.recovery_paused",
                };
                assert_eq!(why, word(locale, cause), "{locale} {name}");
            }
            if light == "idle" {
                assert_eq!(why, word(locale, "status.recovery_idle"))
            }
            if light == "attention" {
                assert_ne!(why, word(locale, "status.recovery_on"))
            }
        }
    }
}

#[test]
fn the_first_headline_is_in_the_windows_language() {
    for &locale in l10n::LOCALES {
        let loading = Hero::read(locale, &Data::new(), 0.);
        assert_eq!(loading.headline, word(locale, "status.loading"), "{locale}");
    }
}

#[cfg(not(car_product_file))]
#[test]
fn every_watcher_matches_the_tray_with_its_popup_open() {
    use crate::display::{items, number, text};
    use car_brand::tray_motion::ICON_FOR_LIGHT;
    use car_machine::json::{self, Map};
    use car_surface::wire::Reply;

    // test_gui_v065_taskbar checks these answers against the tray's own observation.
    let table = json::from_slice(include_bytes!(
        "../../../../../tests/data/taskbar_vectors.json"
    ))
    .unwrap()
    .into_object()
    .unwrap();
    let now = number(&table, "now");
    let rows = items(&table, "rows");
    let vectors = items(&table, "vectors");
    assert_eq!(vectors.len(), 560);
    for vector in vectors {
        let Value::Object(v) = vector else { panic!() };
        let name = text(v, "name").unwrap();
        let mut map = Map::new();
        map.insert("ok".into(), true.into());
        map.insert("status".into(), v["status"].clone());
        match &v["rows"] {
            Value::Null => {
                map.insert("pending_error".into(), "unavailable".into());
            }
            Value::Array(ids) => {
                let pending = ids
                    .iter()
                    .map(|id| {
                        let Value::Int(i) = id else { panic!() };
                        rows[usize::try_from(i.as_i64().unwrap()).unwrap()].clone()
                    })
                    .collect();
                map.insert("pending".into(), Value::Array(pending));
            }
            _ => panic!("{name}"),
        }
        map.insert("history".into(), Value::Array(vec![]));
        map.insert("week".into(), Value::Object(Map::new()));
        let mut data = Data::new();
        data.complete(
            crate::data::Read::Dashboard,
            Ok(Reply::read(Value::Object(map)).unwrap()),
            0,
        );
        assert!(data.snapshot.is_some(), "{name}");
        let icon = ICON_FOR_LIGHT.at(taskbar(&data, now).name()).s();
        assert_eq!(icon, text(v, "icon").unwrap(), "{name}");
        match name {
            "an older watcher owns the state, watching, on" => {
                assert_eq!(Hero::read("en", &data, now).light, State::Attention);
            }
            "not running, on, one submitted (queued), listed" => {
                assert_eq!(Hero::read("en", &data, now).light, State::Idle);
            }
            _ => {}
        }
    }
}
