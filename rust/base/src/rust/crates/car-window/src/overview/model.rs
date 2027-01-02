use crate::{
    data::Data,
    display::{Words, conversation, number, object, text, yes},
};
use car_machine::json::{Map, Value};
use car_surface::wire::Part;

#[derive(Debug)]
pub(super) struct Model {
    pub now: [String; 4],
    pub week: [String; 4],
    pub lines: [String; 4],
    pub recent: Vec<(String, String)>,
    pub empty: String,
    pub stopped: bool,
    pub relay: bool,
}
impl Model {
    pub fn next(w: &Words<'_>) -> String {
        let data = w.data;
        if let Some(dash) = &data.snapshot
            && matches!(&dash.status,Part::Got(s) if yes(s.as_map(),"enabled"))
            && let Some(next) = data.counts().and_then(|c| c.next)
        {
            if next <= data.now {
                w.s("overview.due")
            } else {
                w.field("overview.next", "time", w.countdown(next - data.now))
            }
        } else {
            String::new()
        }
    }
    pub fn read(locale: &str, data: &Data) -> Self {
        let w = Words { locale, data };
        let unreadable = w.s(data.unreadable());
        let loading = data.snapshot_wait;
        let mut model = Self {
            relay: Words::keeps_relay(),
            now: std::array::from_fn(|_| {
                if loading || data.snapshot.is_some() {
                    "-".into()
                } else {
                    w.s("diag.unknown")
                }
            }),
            week: std::array::from_fn(|_| "-".into()),
            lines: [
                if loading {
                    "-".into()
                } else {
                    unreadable.clone()
                },
                String::new(),
                String::new(),
                String::new(),
            ],
            recent: vec![],
            empty: if loading {
                w.s("status.loading")
            } else {
                unreadable
            },
            stopped: data
                .status
                .as_ref()
                .is_some_and(|s| s.as_map().get("watcher_running") == Some(&Value::Bool(false))),
        };
        let Some(dash) = &data.snapshot else {
            return model;
        };
        // A partial failure leaves the last status facts. A whole failure above clears them.
        if let Some(s) = data.dashboard_status() {
            let status = s.as_map();
            let none = Map::new();
            let watcher = object(status, "watcher").unwrap_or(&none);
            let engine = text(watcher, "engine_state").unwrap_or("unknown");
            model.now = [
                w.recovery(status),
                w.watcher(status, watcher, false),
                data.lookup(locale, &format!("engine.{engine}"))
                    .unwrap_or_else(|| engine.to_owned()),
                w.ago(number(watcher, "last_tick_at")),
            ];
            model.lines[3] = w.waiting_line(watcher, yes(status, "watcher_running"));
        }
        if let Some(relay) = data.dashboard_status().and_then(|s| w.relay(s.as_map())) {
            model.relay = true;
            model.now[2] = relay;
        } else if model.relay {
            model.now[2] = w.s("diag.unknown");
        }
        if let Part::Got(Value::Object(m)) = &dash.week {
            let count = |key| (number(m, key) as i32).to_string();
            model.week = [
                count("interruptions_detected"),
                count("continuations_submitted"),
                (object(m, "outcomes").map_or(0., |o| number(o, "recovered")) as i32).to_string(),
                w.rate(m),
            ];
        }
        if let Some(c) = data.counts() {
            model.lines[0] = if c.waiting + c.running == 0 {
                w.s("overview.none_waiting")
            } else {
                w.field("overview.waiting_count", "n", c.waiting)
            };
            model.lines[1] = Self::next(&w);
            if c.running > 0 {
                model.lines[2] = w.field("overview.running_count", "n", c.running)
            }
        }
        if let Part::Got(history) = &dash.history {
            model.empty = w.s("history.empty");
            let mut latest: Vec<_> = data
                .recent
                .as_ref()
                .unwrap_or(history)
                .iter()
                .map(|row| row.record().to_row())
                .map(|m| (number(m, "outcome_at"), m))
                .collect();
            latest.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (at, m) in latest {
                if at > 0. {
                    model.recent.push((
                        conversation(m),
                        format!("{}  ·  {}", w.code_label(m), w.ago(at)),
                    ));
                    if model.recent.len() == 4 {
                        break;
                    }
                }
            }
        }
        model
    }
}

#[test]
fn card_boundary_relay_before_any_reading() {
    let keeps = matches!(car_brand::product_text!(relay, ""), "yes");
    for waiting in [true, false] {
        let mut data = Data::new();
        data.snapshot_wait = waiting;
        let model = Model::read("en", &data);
        assert_eq!(model.relay, keeps);
        if keeps && !waiting {
            assert_eq!(model.now[2], data.word("en", "diag.unknown"));
        }
    }
}
