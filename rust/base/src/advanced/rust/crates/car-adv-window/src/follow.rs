use crate::{find::Sheet, model::*};
use car_machine::json::Map;
use car_ui::list::Row;
use car_window::{
    data::Data,
    display::{Words, number, yes},
};

impl Catalog {
    pub fn follow(&self, d: &Data, r: &Map, conversation: &str) -> Sheet {
        let w = Words {
            locale: &self.locale,
            data: d,
        };
        let mut sheet = Sheet::default();
        sheet.title = format!("{} - {conversation}", self.w("follow.title"));
        sheet.columns = vec![
            (w.s("timeline.col_time"), 150),
            (w.s("timeline.col_event"), 418),
        ];
        if !yes(r, "done") {
            sheet.note = self.w("follow.failed");
            return sheet;
        }
        let link = match get(r, "link") {
            k @ ("exact" | "time") => k,
            _ => match get(r, "why") {
                k @ ("ambiguous" | "no_record") => k,
                _ => "not_found",
            },
        };
        sheet.note = self.w(&format!("follow.link.{link}"));
        let n = int(r, "occurrences");
        if n > 1 {
            sheet.note += " ";
            sheet.note += &self
                .fill("follow.series", "n", int(r, "occurrence"))
                .replace("{of}", &self.embed(n))
        }
        let mut add = |t: f64, event: String| {
            let stamp = if t > 0. {
                w.embed(w.when(t))
            } else {
                String::new()
            };
            sheet
                .rows
                .push(Row::new(sheet.rows.len().to_string(), vec![stamp, event]))
        };
        add(number(r, "sent_at"), self.w("follow.sent"));
        add(
            number(r, "delivered_at"),
            self.w(if link == "exact" {
                "follow.delivered_turn"
            } else {
                "follow.delivered"
            }),
        );
        for step in maps(r, "steps") {
            let mut limit = get(step, "limit_type")
                .split(',')
                .filter_map(|k| k.strip_suffix('m')?.parse::<i32>().ok())
                .filter(|n| *n > 0)
                .map(|n| self.window(n))
                .collect::<Vec<_>>()
                .join(", ");
            if limit.is_empty() {
                let key = get(step, "category");
                limit = d
                    .lookup(&self.locale, &format!("reason.{key}"))
                    .or_else(|| d.lookup(&self.locale, &format!("field.recover_{key}")))
                    .unwrap_or_else(|| key.replace('_', " "));
            }
            add(
                number(step, "detected_at"),
                self.w("follow.cut").replace("{limit}", &limit),
            );
            if get(step, "stage") == "waiting" && number(step, "reset_at") > 0. {
                add(number(step, "reset_at"), self.w("follow.reset"))
            }
            let code = get(step, "code");
            let state = d
                .lookup(&self.locale, &format!("code.{code}"))
                .unwrap_or_else(|| code.replace('_', " "));
            add(
                number(step, "outcome_at"),
                self.w("follow.recovery").replace("{state}", &state),
            )
        }
        let end = match get(r, "end") {
            k @ ("still_running" | "finished" | "waiting" | "recovering" | "recovered"
            | "ended") => k,
            _ => "unknown",
        };
        add(0., self.w(&format!("follow.end.{end}")));
        sheet
    }
}
