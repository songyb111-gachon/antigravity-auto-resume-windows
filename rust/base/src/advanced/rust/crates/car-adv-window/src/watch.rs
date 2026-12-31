//! Last card, after choices and samples. Only the answers the window
//! understands have dedicated labels. Never display an unknown wire token.
use crate::{frame::*, joined::numeric, model::*};
use car_machine::json::Map;
use car_ui::{theme::Token, tree::NodeId};
use car_window::{
    data::Data,
    display::{Words, number, yes},
    page::View,
};
impl Catalog {
    pub fn watch_lines(&self, d: &Data, m: &Map) -> Vec<(String, Token)> {
        let mut lines = vec![];
        let watched = numeric(m, "watched_since");
        if !yes(m, "done") || !watched && maps(m, "entries").next().is_none() {
            return lines;
        }
        let w = Words {
            data: d,
            locale: &self.locale,
        };
        if watched {
            lines.push((
                self.fill("watchlog.since", "time", w.when(number(m, "watched_since"))),
                Token::Ink,
            ));
        }
        for r in maps(m, "entries") {
            let answer = match get(r, "answer") {
                k @ ("hold"
                | "client_id"
                | "admit"
                | "as_network_transient"
                | "as_timeout"
                | "as_rate_limit_transient"
                | "as_server_5xx"
                | "as_stream_interrupted"
                | "capacity"
                | "early"
                | "resend"
                | "send_now"
                | "text"
                | "sender"
                | "tick"
                | "start_route"
                | "unloaded"
                | "records"
                | "power"
                | "verified_reset") => k,
                _ => "other",
            };
            let last = if numeric(r, "last") {
                self.embed(w.when(number(r, "last")))
            } else {
                "-".into()
            };
            lines.push((
                format!(
                    "{} · {}: {} · {}: {}",
                    self.w(&format!("watchlog.answer.{answer}")),
                    self.w("watchlog.times"),
                    int(r, "count"),
                    self.w("watchlog.last"),
                    last
                ),
                Token::Ink,
            ));
        }
        if watched && maps(m, "entries").next().is_none() {
            lines.push((self.w("watchlog.none"), Token::Secondary))
        }
        if yes(m, "full") && numeric(m, "from") {
            lines.push((
                self.fill("watchlog.from", "time", w.when(number(m, "from"))),
                Token::Secondary,
            ))
        }
        lines.push((self.w("watchlog.note"), Token::Secondary));
        lines
    }
    pub fn watch_card(&self, v: &mut View<'_>, p: NodeId, r: &Map) {
        if get(r, "kind") == "action" {
            return;
        }
        let Some(log) = self.cards.get("advanced-watch-log") else {
            return;
        };
        let lines = self.watch_lines(v.data, log);
        if !lines.is_empty() {
            let panel = card(v, p, self.w("watchlog"));
            for (s, token) in lines {
                line(v, panel, s, token)
            }
        }
    }
}
#[test]
fn empty_unknown_and_full_watch_logs() {
    let c = Catalog {
        words: crate::tests::english(),
        locale: "en".into(),
        ..Default::default()
    };
    let d = Data::default();
    let lines = |s| c.watch_lines(&d, &crate::tests::map(s));
    assert!(lines(r#"{"done":true,"entries":[]}"#).is_empty());
    assert_eq!(
        lines(r#"{"done":true,"watched_since":1}"#)[1].0,
        c.w("watchlog.none")
    );
    let full = lines(
        r#"{"done":true,"entries":[{"answer":"unexpected","count":2},{"answer":"power","last":1}],"full":true,"from":1}"#,
    );
    assert_eq!(full.len(), 4);
    assert!(full[0].0.starts_with(&c.w("watchlog.answer.other")) && full[0].0.ends_with(": -"));
    assert!(full[1].0.starts_with(&c.w("watchlog.answer.power")));
    assert_eq!(full[3].0, c.w("watchlog.note"));
}
