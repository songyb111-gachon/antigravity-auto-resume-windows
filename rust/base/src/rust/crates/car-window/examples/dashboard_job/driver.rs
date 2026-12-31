use canned::Canned;
use car_platform::ui::{
    Drawing,
    text::{Reading, Typesetter},
};
use car_ui::{
    chrome::{CaptionButton, Spoken},
    clock::Clock,
    controls::{Ability, Control, Input, Where, button::Button, pill::Pill, tab::Tab},
    layout::{Flow, Style},
    light::Light,
    render_job::{
        self, Answers,
        window::{self, Frame, Look, Stage, Window},
    },
    tree::{Change, Label, NodeId, Room, Tree},
};
use car_window::{
    data::Data,
    header::{Layout, Shell},
    hero::Hero,
    page::{Book, Message, View, measure},
    plug::{NoPlug, WindowPlug},
    reopen::PAGES,
};
use std::{mem, time::Duration};

type Factory = fn(&Data, &Answers, &str) -> Box<dyn WindowPlug>;
fn run(factory: Factory) {
    let code = std::panic::catch_unwind(|| {
        if std::env::args_os().len() != 1 {
            return 2;
        }
        let Some(job) = std::env::var_os(render_job::JOB).filter(|v| !v.is_empty()) else {
            return 2;
        };
        window::run(
            std::path::Path::new(&job),
            &mut Dashboard {
                factory: Some(factory),
                ..Default::default()
            },
        )
    })
    .unwrap_or(2);
    std::process::exit(code)
}

#[derive(Default)]
struct Dashboard {
    factory: Option<Factory>,
    form: Option<Form>,
    epoch: Option<f64>,
}
struct Form {
    plug: Box<dyn WindowPlug>,
    _drawing: Drawing,
    setter: Typesetter,
    book: Book,
    pipe: Canned,
    data: Data,
    shell: Shell,
    faced: Option<(String, bool)>,
    busy: bool,
    base: f64,
}
fn layout<'a>(look: &'a Look, clock: &'a Clock, setter: &'a Typesetter) -> Layout<'a> {
    // The published Simplified Chinese window uses its wider opening size.
    let (width, height) = match look.locale.as_str() {
        "zh-CN" => (1100., 595.),
        _ => (1000., 618.),
    };
    let room = Room {
        width: (width * look.scale).round_ties_even() as i32,
        height: (height * look.scale).round_ties_even() as i32,
        scale: look.scale,
        flow: look.flow,
    };
    Layout {
        room,
        locale: &look.locale,
        clock,
        theme: &look.theme,
        measure: measure(setter, room),
        commands: CAPTIONS.map(str::to_owned),
        dirty: false,
        note: false,
    }
}
// No HWND to supply the three system names in the job. Reuse its
// existing targets for the offscreen accessibility tree.
const CAPTIONS: [&str; 3] = ["minimise", "maximise", "close"];
fn names(s: &Shell) -> Vec<(String, NodeId)> {
    let mut out = s
        .names
        .iter()
        .zip(&s.tabs)
        .map(|(key, &id)| (format!("page.{key}"), id))
        .collect::<Vec<_>>();
    if let Some([restore, save]) = s.footer {
        out.extend([("restore".into(), restore), ("save".into(), save)])
    }
    let mut tool = false;
    if let Some(id) = s.nodes.id("tool.window") {
        s.tree.walk(|node| tool |= node.id == id)
    }
    for &(key, id) in &s.nodes.named {
        if tool && key.starts_with("dialog.") || key.starts_with("tool.") {
            continue;
        }
        out.push((key.into(), id))
    }
    if tool {
        for (name, k) in [
            ("dialog.window", "tool.window"),
            ("dialog.close", "tool.close"),
        ] {
            out.push((name.into(), s.nodes.id(k).unwrap()))
        }
    }
    out.extend([
        ("header.light".into(), s.light),
        ("header.headline".into(), s.labels[0]),
        ("header.detail".into(), s.labels[1]),
    ]);
    for (name, id) in CAPTIONS.into_iter().zip(s.captions) {
        out.push((name.into(), id))
    }
    if let Some(id) = s.pill {
        out.push(("version".into(), id))
    }
    out
}
fn empty() -> Tree {
    Tree::new(Style::default(), None)
}
fn ms(n: f64) -> Duration {
    Duration::try_from_secs_f64(n / 1000.).unwrap_or_default()
}
impl Window for Dashboard {
    fn open(&mut self, look: &Look, a: &Answers) -> Result<Stage, String> {
        let drawing = Drawing::for_job().map_err(|e| e.to_string())?;
        let setter = Typesetter::new(
            &drawing,
            &look.locale,
            if look.flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        let pipe = Canned::new()?;
        let mut data = Data::new();
        let base = self
            .epoch
            .or_else(|| std::env::var("CODEX_AR_STILL_NOW").ok()?.parse().ok())
            .unwrap_or(1_800_000_000.);
        data.now = base;
        data.still_shift = Some(
            std::env::var("CODEX_AR_STILL_CLOCK")
                .ok()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|n| *n > 0.)
                .unwrap_or(base)
                - base,
        );
        let mut book = Book::default();
        pipe.settle(&mut data, a, &mut book)?;
        data.load("overview", "general", 0, 0);
        pipe.settle(&mut data, a, &mut book)?;
        let plug = self.factory.map_or_else(
            || Box::new(NoPlug) as Box<dyn WindowPlug>,
            |make| make(&data, a, &look.locale),
        );
        data.extra_pages = plug.pages().iter().map(|p| p.name).collect();
        plug.snapshot(data.snapshot.as_ref());
        let arrived = Clock::at_moment(Duration::ZERO);
        let mut shell = layout(look, &arrived, &setter).mount(
            &data,
            &Hero::read(&look.locale, &data, base),
            plug.as_ref(),
            &mut book,
        );
        book.send(Message::Shown, &data);
        pipe.settle(&mut data, a, &mut book)?;
        let stage = Stage {
            size: (shell.room.width as u32, shell.room.height as u32),
            named: names(&shell),
            boxes: vec![],
            tree: mem::replace(&mut shell.tree, empty()),
            veil: None,
        };
        self.form = Some(Form {
            plug,
            _drawing: drawing,
            setter,
            book,
            pipe,
            data,
            shell,
            faced: None,
            busy: false,
            base,
        });
        Ok(stage)
    }
    fn put(
        &mut self,
        stage: &mut Stage,
        look: &Look,
        f: Frame<'_>,
        clock: &Clock,
        a: &Answers,
        notes: &mut Vec<String>,
    ) -> Result<bool, String> {
        let form = self.form.as_mut().ok_or("no form")?;
        mem::swap(&mut stage.tree, &mut form.shell.tree);
        let result = form.put(look, f, clock, a, notes);
        stage.named = names(&form.shell);
        if let Some(toggle) = form.shell.nodes.id("overview.toggle") {
            let action = if form.data.enabled == Some(false) {
                "action.resume"
            } else {
                "action.pause"
            };
            stage.named.push((action.into(), toggle));
        }
        mem::swap(&mut stage.tree, &mut form.shell.tree);
        // The page is where the frame scrolled it to, and the list opens there.
        stage.tree.settle(clock);
        stage.boxes = car_window::pages::settings::row_boxes(&stage.tree, form.shell.room, clock);
        stage.veil = car_window::timeline::separate_veil(&mut stage.tree, &look.theme);
        // Geometry probes ask the same placement function as the row menu.
        if let Some(cases) = f.map("menu_places").as_array() {
            use car_platform::ui::Pixels;
            for (i, case) in cases.iter().enumerate() {
                let read = |j: usize| {
                    case[j]
                        .as_i64()
                        .and_then(|n| i32::try_from(n).ok())
                        .ok_or("bad menu rectangle")
                };
                let (x, y, w, h) = (read(0)?, read(1)?, read(2)?, read(3)?);
                let area = Pixels::new(0, 0, read(4)?, read(5)?);
                let anchor = Pixels::new(x, y, 0, 0);
                let pos =
                    car_ui::menu::place(area, anchor, (w, h), None, Flow::LeftToRight, look.scale);
                stage.boxes.push((format!("menu.place.{i}"), pos));
            }
        }
        result.map(|_| false)
    }
}
impl Form {
    fn put(
        &mut self,
        look: &Look,
        f: Frame<'_>,
        clock: &Clock,
        a: &Answers,
        notes: &mut Vec<String>,
    ) -> Result<(), String> {
        let page = f.text("page").unwrap_or("overview");
        if !PAGES.contains(&page) && !self.data.extra_pages.contains(&page) {
            return Err(format!("no page called {page} is in this window"));
        }
        self.data
            .frame_time(self.base + f.number("clock").unwrap_or_default() / 1000.);
        let switch = page != self.data.page;
        if switch {
            self.data.show(page, 0)
        }
        if page == "settings"
            && let Some(section) = f.text("section")
            && section != self.data.section
        {
            self.data.select_section(section)
        }
        self.pipe.settle(&mut self.data, a, &mut self.book)?;
        self.plug.snapshot(self.data.snapshot.as_ref());
        let busy = f.map("busy").as_bool().unwrap_or(false);
        if self.busy != busy {
            self.busy = busy;
            self.data.busy.change(false, busy)
        }
        let hero = Hero::read(&look.locale, &self.data, self.data.now);
        let layout = layout(look, clock, &self.setter);
        let s = &mut self.shell;
        if switch {
            let mut next = layout.mount(&self.data, &hero, self.plug.as_ref(), &mut self.book);
            for (i, &id) in next.tabs.iter().enumerate() {
                if let Some(old) = s.tree.get::<Spoken<Tab>>(s.tabs[i]) {
                    next.tree.change::<Spoken<Tab>>(id, |t| {
                        t.0 = old.0.clone();
                        t.0.set_chosen(clock, next.names[i] == page)
                    });
                }
            }
            if let Some(old) = s.tree.get::<Spoken<Light>>(s.light) {
                next.tree.change::<Spoken<Light>>(next.light, |t| {
                    t.0 = old.0.clone();
                    Some(Change::Look)
                });
            }
            *s = next;
            self.book.send(Message::Shown, &self.data);
            self.pipe.settle(&mut self.data, a, &mut self.book)?;
        }
        // Edition cards can arrive after Message::Shown (for example,
        // a fleet read). Mount their settled state on the same frame.
        if !self.data.extra_pages.is_empty()
            && mem::take(&mut self.book.rebuild)
            && !self.plug.render_state(page)
        {
            *s = layout.mount(&self.data, &hero, self.plug.as_ref(), &mut self.book);
        }
        let mut view = View {
            tree: &mut s.tree,
            host: s.page,
            nodes: &mut s.nodes,
            data: &self.data,
            locale: &look.locale,
            theme: &look.theme,
            clock,
            room: s.room,
            measure: layout.measure,
            plug: self.plug.as_ref(),
        };
        self.book.update(&mut view);
        self.book.render(f, &mut view, a, notes);
        let dialog = car_window::tools::render_dialog(f, &mut view, a, notes);
        car_window::timeline::tool_frame(s, f, dialog);
        let sweep = f
            .number("sweep")
            .filter(|ms| *ms >= 0. && *ms < car_ui::light::SWEEP.as_millis() as f64);
        s.tree.change::<Spoken<Light>>(s.light, |l| {
            l.0.set(clock, &hero.headline, hero.light);
            l.0.pin_sweep(sweep.map(ms));
            Some(Change::Look)
        });
        s.tree
            .change::<Label>(s.labels[0], |l| l.set_text(&hero.headline));
        s.tree.change::<Label>(s.labels[1], |l| {
            l.set_text(&hero.detail);
            let arrival = sweep.and_then(|v| car_window::app::arrival::arrive(v, look.scale));
            l.arrival(arrival);
            Some(Change::Size)
        });
        for id in s.footer.into_iter().flatten() {
            s.tree.change::<Spoken<Button>>(id, |b| {
                b.0.set_ability(clock, if busy { Ability::Busy } else { Ability::Ready })
            });
        }
        s.tree.arrange_slots(s.room, layout.measure, &s.slots);
        s.pin_day(
            &look.theme,
            layout.measure,
            f.number("scene_ms")
                .or_else(|| f.number("moment"))
                .unwrap_or_default()
                .max(0.),
        );
        let scroll = f.map("scroll");
        if let Some(id) = s.nodes.scroll
            && !self.plug.render_state(page)
        {
            s.tree.scroll(id, |p| {
                p.notched(
                    scroll["notches"].as_u64().unwrap_or_default().min(10000) as u32,
                    scroll["glide_ms"].as_f64().filter(|x| *x >= 0.).map(ms),
                )
            });
        }
        let down = f.text("pressed");
        let next = down
            .or_else(|| f.text("hover"))
            .map(|key| (key.to_owned(), down.is_some()));
        if self.faced != next || switch {
            if let Some((name, _)) = self.faced.take() {
                face(s, &name, clock, None);
            }
            if let Some((key, pressed)) = &next
                && !face(s, key, clock, Some(*pressed))
            {
                notes.push(format!("no control is called {key}"))
            }
            self.faced = next;
        }
        Ok(())
    }
}
fn face(s: &mut Shell, name: &str, clock: &Clock, down: Option<bool>) -> bool {
    let Some((_, id)) = names(s).into_iter().find(|(k, _)| k == name) else {
        return false;
    };
    let place = Where {
        clock,
        rect: s.tree.rect(id),
        flow: s.room.flow,
        scale: s.room.scale,
    };
    let at = place.rect.centre();
    let mut send = |event| {
        macro_rules! give {
            ($kind:ty) => {
                s.tree
                    .change::<$kind>(id, |c| c.handle(place, event).change)
            };
        }
        if s.tabs.contains(&id) {
            s.tree
                .change::<Spoken<Tab>>(id, |t| t.0.handle(place, event).change)
        } else if s.captions.contains(&id) {
            give!(CaptionButton)
        } else if s.pill == Some(id) {
            s.tree
                .change::<Spoken<Pill>>(id, |p| p.0.handle(place, event).change)
        } else {
            s.tree
                .change::<Spoken<Button>>(id, |b| b.0.handle(place, event).change)
        }
    };
    match down {
        None => {
            send(Input::Lost);
            send(Input::Leave)
        }
        Some(pressed) => {
            send(Input::Move(at));
            if pressed {
                send(Input::Down(at))
            }
        }
    }
    true
}
