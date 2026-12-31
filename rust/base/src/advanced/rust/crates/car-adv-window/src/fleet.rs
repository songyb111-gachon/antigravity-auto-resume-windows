use crate::{frame::*, keep_on::button, model::*, options::edit, page::Features, status::status};
use car_machine::json::Map;
use car_platform::ui::{
    desktop::{Native, Picked},
    window::{Event, Pointer},
};
use car_surface::wire::Reply;
use car_ui::{
    controls::Where,
    edit::{Kind, TextField},
    layout::Style,
    list::{Column, List, Row},
    scroll::Wheel,
    theme::{Role, Token},
    tree::{Change, NodeId},
};
use car_window::{
    data::Data,
    display::{Words, number, object, yes},
    page::{Ask, Effect, Key, Message, Page, ResultOf, View},
    pages::PageSpec,
};

fn typed(s: &str) -> &str {
    s.trim().trim_matches('"').trim()
}
impl Catalog {
    pub fn fleet_stand(&self, s: &str) -> String {
        match s {
            "unset" | "missing" | "held" | "not_ours" | "late" => {
                self.w(&format!("fleet.stand.{s}"))
            }
            "inside" | "link" | "invalid" => self.w("fleet.stand.refused"),
            _ => String::new(),
        }
    }
    fn peer(&self, w: &Words<'_>, r: &Map) -> Row {
        let seen = get(r, "seen");
        let at = number(r, "written_at");
        let next = number(r, "next_check_at");
        let state = match seen {
            "old" => self.w("fleet.state.not_seen"),
            "quiet" => self.fill("fleet.state.last_heard", "time", w.clock_time(at)),
            _ if get(r, "watcher") == "stopped" => self.w("fleet.state.stopped"),
            _ => self.w(match get(r, "recovery") {
                "paused" => "fleet.state.paused",
                "observe_only" => "fleet.state.observing",
                _ => "fleet.state.running",
            }),
        };
        let alias = get(r, "alias");
        let mut row = Row::new(
            alias,
            vec![
                alias.into(),
                state,
                if seen == "old" {
                    String::new()
                } else {
                    int(r, "pending").to_string()
                },
                if next > 0. {
                    self.embed(w.clock_time(next))
                } else {
                    String::new()
                },
                match seen {
                    "clock" => self.w("fleet.state.clock"),
                    "old" => self.embed(w.when(at)),
                    _ => self.embed(w.clock_time(at)),
                },
            ],
        );
        row.quiet = seen == "old";
        row
    }
    fn fleet_list(&self, v: &mut View<'_>, m: &Map) {
        let title = self.w("fleet.title");
        let p = card(v, v.host, title.clone());
        let w = Words {
            locale: v.locale,
            data: v.data,
        };
        let rows: Vec<_> = maps(m, "peers").map(|r| self.peer(&w, r)).collect();
        let mut said = self.fleet_stand(get(m, "stand"));
        if said.is_empty() && rows.is_empty() {
            said = self.w("fleet.stand.none");
        }
        if int(m, "ignored") > 0 {
            said.push(' ');
            said.push_str(&self.fill("fleet.ignored", "n", int(m, "ignored")));
        }
        line(v, p, said.trim().to_owned(), Token::Secondary);
        if rows.is_empty() {
            return;
        }
        let cols = [
            ("pc", 190),
            ("state", 150),
            ("waiting", 80),
            ("next", 140),
            ("written", 150),
        ]
        .map(|(key, n)| Column::new(self.w(&format!("fleet.col.{key}")), n, 48., 0.))
        .to_vec();
        let h = 34. * (rows.len().min(6) + 1) as f32 + 4.;
        let mut l = List::new(
            title,
            cols,
            List::header_height(&v.measure),
            v.measure
                .measure
                .font_height(Role::Body.style(v.measure.text)),
        )
        .unchosen();
        l.locale = v.locale.into();
        let id = put(v, p, Style::default().least(0., h), l);
        v.nodes.name("other.pcs", id);
        let pos = Where {
            rect: v.tree.rect(id),
            clock: v.clock,
            flow: v.room.flow,
            scale: v.room.scale,
        };
        v.tree.change::<List>(id, |l| Some(l.replace(pos, rows)));
    }
}
impl Features {
    fn fleet_value<'a>(&'a self, m: &'a Map, key: Key) -> &'a str {
        self.fields
            .edits
            .get(key)
            .map(TextField::value)
            .unwrap_or_else(|| get(m, key.trim_start_matches("fleet.")))
    }
    pub fn fleet_ready(&self, m: &Map) -> bool {
        !self.fleet_value(m, "fleet.alias").trim().is_empty()
            && !typed(self.fleet_value(m, "fleet.folder")).is_empty()
    }
    pub fn fleet_card(&self, v: &mut View<'_>, p: NodeId, row: &Map) {
        let c = &self.c;
        let Some(m) = c
            .cards
            .get("advanced-fleet")
            .filter(|_| c.open == "fleet_view")
        else {
            return;
        };
        if !standing(row) && get(m, "folder").is_empty() {
            return;
        }
        let panel = card(v, p, c.w("fleet.card"));
        if !standing(row) {
            line(v, panel, c.w("fleet.off_note"), Token::Secondary);
            return;
        }
        line(v, panel, c.w("fleet.help"), Token::Secondary);
        for (key, limit, width) in [("fleet.alias", 32, 260.), ("fleet.folder", 248, 360.)] {
            let label = c.w(key);
            caption(v, panel, label.clone());
            let editor =
                self.fields
                    .field(key, &label, Kind::Line, limit, self.fleet_value(m, key));
            edit(v, panel, key, editor, width);
            if key == "fleet.alias" {
                line(v, panel, c.w("fleet.alias_help"), Token::Secondary);
            }
        }
        let help = c.w("fleet.folder_help");
        let s = if typed(self.fleet_value(m, "fleet.folder")).is_empty() {
            format!("{} {help}", c.w("fleet.no_folder"))
        } else {
            help
        };
        line(v, panel, s, Token::Secondary);
        button(v, panel, "fleet.pick", &c.w("fleet.pick"), true);
        button(v, panel, "fleet.save", &c.w("fleet.save"), true);
        if get(m, "stand") != "unset" {
            line(v, panel, c.fleet_stand(get(m, "stand")), Token::Secondary)
        }
    }
    pub fn fleet_action(&mut self, k: Key, out: &mut Vec<Effect>) {
        let Some(m) = self.c.cards.get("advanced-fleet") else {
            return;
        };
        if !self.c.row().is_some_and(standing) {
            return;
        }
        if k == "fleet.pick" {
            out.push(Effect::Ask(
                k,
                Ask::Windows(Native::File {
                    title: self.c.w(k),
                    save_as: None,
                    folder: true,
                }),
            ))
        } else if k == "fleet.save" && self.fleet_ready(m) {
            self.act(
                "advanced-fleet-save",
                fields([
                    ("alias", self.fleet_value(m, "fleet.alias").into()),
                    ("folder", typed(self.fleet_value(m, "fleet.folder")).into()),
                    ("generation", self.c.generation()),
                ]),
                out,
            )
        }
    }
    pub fn picked_folder(&mut self, r: ResultOf, out: &mut Vec<Effect>) {
        if let ResultOf::Windows(Picked::File(path)) = r
            && let Some(s) = path.to_str()
        {
            let mut e = self.fields.field(
                "fleet.folder",
                &self.c.w("fleet.folder"),
                Kind::Line,
                248,
                "",
            );
            e.load(s);
            self.fields.changed("fleet.folder", e);
            out.push(Effect::Rebuild)
        }
    }
}
#[derive(Default)]
struct Overview {
    warm: Features,
    badge: Option<Map>,
    feed: Option<Key>,
    fleet: Option<Map>,
    next: f64,
    reading: bool,
    revision: u64,
    on: bool,
}
pub const OVERVIEW: PageSpec = PageSpec {
    name: "edition.overview",
    tab: "",
    create: || Box::<Overview>::default(),
};
impl Page for Overview {
    fn build(&mut self, v: &mut View<'_>) {
        self.warm.shared = crate::lists::shared(v);
        let c = &mut self.warm.c;
        c.locale = v.locale.into();
        c.preference = preference(v.data, v.locale);
        if let Some(flag) = v.plug.shared_flag("feed") {
            self.warm.feed = flag;
        }
        if c.words.is_empty() {
            c.words = v.plug.catalog().unwrap_or_default()
        }
        v.plug.adopt_catalog(v.locale, &c.words);
        // A hidden extension leaves no gutter below the Overview grid.
        // Keep the host mounted for the next snapshot or fleet reply.
        if self.feed.is_none()
            && !(self.on && self.fleet.is_some())
            && let Some(root) = v.tree.holder(v.host)
        {
            v.tree.set_style(root, column(0.));
        }
        if c.words.is_empty() {
            return;
        }
        if let Some(key) = self.feed {
            fact(v, v.host, c.w("feed.label"), c.w(key));
        }
        if self.on
            && let Some(m) = &self.fleet
        {
            c.fleet_list(v, m)
        }
    }
    fn receive(&mut self, msg: Message, d: &Data, out: &mut Vec<Effect>) {
        match msg {
            Message::Shown | Message::Tick
                if matches!(msg, Message::Shown) || self.revision != d.snapshot_revision =>
            {
                self.revision = d.snapshot_revision;
                self.warm.counts(out);
                let badge = status(d);
                if self.warm.c.words.is_empty()
                    || self.warm.c.list.is_empty()
                    || badge != self.badge.as_ref()
                {
                    self.badge = badge.cloned();
                    self.warm.refresh(out);
                }
                let feed = badge
                    .and_then(|s| object(s, "feed"))
                    .and_then(crate::courier::feed_status);
                if self.feed != feed {
                    self.feed = feed;
                    out.push(Effect::Rebuild)
                }
                let enabled = status(d).is_some_and(|m| yes(m, "fleet_on"));
                if self.on != enabled {
                    self.on = enabled;
                    out.push(Effect::Rebuild)
                }
                if enabled && !self.reading && due(d.now, self.next, 60.) {
                    self.reading = true;
                    self.next = d.now + 60.;
                    if let Effect::Call(_, request, work) =
                        call("advanced-fleet", Map::new(), false)
                    {
                        out.push(Effect::Call("overview.fleet", request, work))
                    }
                }
            }
            Message::Reply("overview.fleet", r) => {
                let result = match &r {
                    Ok(Reply::Ok(m)) => object(m, "result").filter(|m| yes(m, "done")),
                    _ => None,
                };
                {
                    self.reading = false;
                    if self.fleet.as_ref() != result {
                        self.fleet = result.cloned();
                        out.push(Effect::Rebuild)
                    }
                }
            }
            Message::Reply(_, _) => self.warm.receive(msg, d, out),
            _ => {}
        }
    }
    fn input(&mut self, e: &Event, _: Option<Key>, v: &mut View<'_>, _: &mut Vec<Effect>) -> bool {
        let Event::Pointer(Pointer::Wheel {
            at,
            notches,
            across,
            ..
        }) = *e
        else {
            return false;
        };
        let Some(id) = v.nodes.id("other.pcs") else {
            return false;
        };
        let pos = Where {
            rect: v.tree.rect(id),
            clock: v.clock,
            scale: v.room.scale,
            flow: v.room.flow,
        };
        if !pos.rect.contains(at) {
            return false;
        }
        let mut used = false;
        v.tree.change::<List>(id, |l| {
            used = l.wheel(pos, (notches * 120.) as i32, Wheel::Lines(3), across);
            used.then_some(Change::Look)
        });
        used
    }
}
#[test]
fn quotes_only_on_folder_and_no_old_pending_count() {
    assert_eq!(typed(" \"D:/ExampleUser\" "), "D:/ExampleUser");
    let c = Catalog::default();
    let d = Data::default();
    let old = c.peer(
        &Words {
            locale: "en",
            data: &d,
        },
        &crate::tests::map(r#"{"seen":"old","pending":9}"#),
    );
    assert!(old.quiet && old.cells[2].is_empty());
}
