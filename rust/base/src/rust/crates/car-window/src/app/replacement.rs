//! A replacement is polled from the same loop as the old window. Only
//! the old window's input and data clock are held, never the message pump.
use super::*;
use crate::reopen::{Check, Decision, Handoff, Look};
use car_machine::json::{Map, Value};
use car_platform::{
    handover,
    spawn::{Child, Spawn, SystemStarter},
    ui::{peer, screen::Monitor},
};
use car_ui::theme::Theme;
use preferences::string;

// A language change replaces the process. Consume the view before starting any children.
const VIEW: &str = "CAR_WINDOW_REPLACEMENT_VIEW";
pub(super) fn restore(plug: &dyn WindowPlug, request: &Request) {
    if request.generation != 0
        && let Some(state) = car_platform::spawn::take_from_environment(VIEW)
    {
        plug.restore_view(&state);
    }
}

fn drawn(theme: &Theme, language: Option<String>) -> Look {
    Look {
        language,
        theme: Some(match theme.appearance() {
            Appearance::Dark => "dark".into(),
            Appearance::Light => "light".into(),
            Appearance::Contrast(colours) => format!("contrast:{colours:?}"),
        }),
        design: Some(theme.design().name().into()),
    }
}

fn preference(words: &car_surface::wire::Strings) -> Option<String> {
    if let Value::Str(s) = &words.preference {
        return s.as_str().map(str::to_owned);
    }
    None
}

pub(super) struct Follow {
    pub(super) place: Option<placement::Place>,
    check: Check,
    next: Request,
    target: Option<Look>,
    first: bool,
    pending: bool,
    reduced: Option<bool>,
    scale: Option<(f64, f64)>,
}

impl Follow {
    pub fn new(request: &Request, theme: &Theme, at: Pixels, data: &Data) -> Self {
        let language = data.words.as_ref().and_then(preference);
        Self {
            place: None,
            check: Check {
                opened: drawn(theme, language),
                generation: request.generation,
                ..Check::default()
            },
            next: Request {
                bounds: Some(at),
                ..request.clone()
            },
            target: None,
            first: false,
            pending: false,
            reduced: None,
            scale: None,
        }
    }

    pub fn late_words(&mut self, data: &Data) {
        let Some(words) = &data.words else { return };
        if words.language.as_str() == Some("en") {
            self.check.opened.language = preference(words);
        } else if !self.next.late_words {
            self.check.late = true;
            self.check.opened.language = Some(String::new());
            self.first = false;
            self.pending = true;
        }
    }

    pub fn observe(&mut self, map: &Map, first: bool, monitor: &Monitor) {
        let prefs = Preferences::from_map(
            map,
            &Request::default(),
            monitor,
            &WinRegistry::current_user(),
        );
        self.remember(map, first, &prefs.theme);
    }

    fn remember(&mut self, map: &Map, first: bool, theme: &Theme) {
        let language = string(map, "interface_language")
            .unwrap_or("system")
            .to_owned();
        self.check
            .opened
            .language
            .get_or_insert_with(|| language.clone());
        self.target = Some(drawn(theme, Some(language)));
        self.next.theme = string(map, "theme").map(str::to_owned);
        self.next.design = string(map, "design").map(str::to_owned);
        self.reduced = Some(Preferences::reduced(map));
        self.first = first;
        self.pending = true;
    }

    pub fn motion(&mut self, quiet: &mut Quiet, clock: &Clock) {
        if let Some(reduced) = self.reduced.take()
            && quiet.reduced != reduced
        {
            quiet.reduced = reduced;
            clock.set_motion(Motion::of(*quiet));
        }
    }
    pub fn monitor_scale(&mut self, dpi: Dpi, factor: f32, fitted: f32) -> f32 {
        self.text_changed(factor, fitted);
        dpi.scale() * factor
    }
    pub fn text_changed(&mut self, from: f32, to: f32) {
        self.scale = Some((from.into(), to.into()));
    }
    fn needed(&mut self) -> bool {
        if let Some((drawn, now)) = self.scale {
            match self.check.scale(drawn, now) {
                Decision::Defer | Decision::AfterSave => return false,
                Decision::Reopen => {
                    self.first = false;
                    self.next.bounds = self
                        .next
                        .bounds
                        .map(|b| reopen::scaled(b, (0, 0), drawn, now));
                    self.scale = None;
                    return true;
                }
                _ => self.scale = None,
            }
        }
        let Some(target) = &self.target else {
            return false;
        };
        if !self.pending {
            return false;
        }
        self.pending = false;
        match self.check.look(target, self.first) {
            Decision::Adopt => self.check.opened = target.clone(),
            Decision::Reopen => return true,
            Decision::Defer | Decision::AfterSave => self.pending = true,
            Decision::Keep => {}
        }
        false
    }

    // Only resolve the monitor when recording or launching a replacement.
    // Keep normal restore bounds when they already belong to that screen.
    fn anchor(&mut self, screens: &Screens, place: Pixels) {
        let Some(monitor) = screens.of(place) else {
            return;
        };
        if let Some(old) = self.next.bounds
            && screens.of(old) != Some(monitor)
        {
            let work = monitor.work;
            let w = old.w.min(work.w);
            let h = old.h.min(work.h);
            self.next.bounds = Some(Pixels::new(
                work.x + (work.w - w) / 2,
                work.y + (work.h - h) / 2,
                w,
                h,
            ));
        }
    }
    fn anchor_maximised(&mut self, window: &Window) {
        if self.next.maximized {
            self.anchor(&Screens::now(), window.place());
        }
    }

    fn remember_window(&mut self, window: &Window, scene: &Scene, data: &Data) {
        let stance = window.stance();
        if stance == Stance::Normal {
            let bounds = window.place();
            if let Some(place) = &mut self.place {
                place.bounds = bounds;
                place.dpi = window.dpi();
            }
            if self.next.bounds != Some(bounds) || self.pending {
                let frame = window.visible_frame();
                let inset = [
                    frame.x - bounds.x,
                    frame.y - bounds.y,
                    bounds.x + bounds.w - frame.x - frame.w,
                    bounds.y + bounds.h - frame.y - frame.h,
                ];
                if inset != [0; 4] && inset.iter().all(|v| (0..=99).contains(v)) {
                    self.next.frame = inset;
                }
                self.next.bounds = Some(bounds);
            }
        }
        self.next.maximized = stance == Stance::Maximised;
        self.next.page = Some(data.page.clone());
        self.next.section = Some(data.section.clone());

        self.next.focus = Some(focus_name(scene, data));
    }
    pub fn record(
        &mut self,
        window: &Window,
        scene: &Scene,
        data: &Data,
        plug: &dyn WindowPlug,
    ) -> String {
        self.remember_window(window, scene, data);
        self.anchor_maximised(window);
        self.recorded(|next| plug.reopen_arguments(next), data)
    }
    /// The command line the installer starts the window with after an update. One that could not leave another app's view
    /// comes back knowing it (HostApp.StuckInside), and late words are the reopen's of this process alone.
    fn recorded(&self, edition: impl Fn(&Request) -> Vec<String>, data: &Data) -> String {
        let mut next = self.next.clone();
        next.generation = self.check.next(false);
        next.arguments(&edition(&next), data.stuck.is_some(), false)
            .join(" ")
    }
    pub fn deferred_note(&self) -> bool {
        self.scale
            .is_some_and(|(a, b)| self.check.scale(a, b) == Decision::AfterSave)
            || self.pending
                && self
                    .target
                    .as_ref()
                    .is_some_and(|t| self.check.look(t, self.first) == Decision::AfterSave)
    }

    pub fn start(
        &mut self,
        window: &Window,
        scene: &Scene,
        data: &Data,
        plug: &dyn WindowPlug,
    ) -> Option<Replacement> {
        self.remember_window(window, scene, data);
        self.check.minimized = window.stance() == Stance::Minimised;
        self.check.disabled = !window.free();
        self.check.busy = data.busy.waiting() || data.busy.starting;
        if !self.needed() {
            return None;
        }
        self.anchor_maximised(window);
        self.next.generation = self.check.next(self.first);
        let exe = std::env::current_exe().ok()?;
        let path = exe.to_str()?.to_owned();
        let mut args = vec![path.clone()];
        args.extend(self.next.arguments(
            &plug.reopen_arguments(&self.next),
            data.stuck.is_some(),
            self.check.late,
        ));
        let mut spawn = Spawn::new(args).with_cwd(exe.parent()?);
        if let Some(state) = plug.replacement_state() {
            let mut env: Vec<_> = std::env::vars_os().collect();
            env.push((VIEW.into(), state.into()));
            spawn = spawn.with_env(env);
        }
        let child = SystemStarter.launch(&spawn).ok()?;
        Some(Replacement {
            child,
            path,
            began: Instant::now(),
        })
    }

    pub fn edits(&mut self, dirty: bool) {
        self.check.dirty = dirty
    }
    pub fn resume(&mut self) {
        self.check.declined = self.target.clone();
    }
}

/// WindowReopen.FocusName.
pub(super) fn focus_name(scene: &Scene, data: &Data) -> String {
    let named = scene.router.focus.and_then(|id| {
        let shell = &scene.shell;
        if let Some(i) = shell.tabs.iter().position(|&t| t == id) {
            return Some(format!("page.{}", shell.names[i]));
        }
        if let Some(name) = shell.nodes.key(id).filter(|k| reopen::focus(k)) {
            return Some(name.to_owned());
        }
        if id == shell.captions[2] {
            return Some("close".into());
        }
        let [restore, save] = shell.footer?;
        if id == restore {
            Some("restore".into())
        } else if id == save {
            Some("save".into())
        } else {
            None
        }
    });
    // Anywhere else, the tab of what is on the screen: a reader starts again there, not at the window's first button.
    named.unwrap_or_else(|| {
        if data.page == "settings" {
            format!("section.{}", data.section)
        } else {
            format!("page.{}", data.page)
        }
    })
}

pub(super) struct Replacement {
    child: Child,
    path: String,
    began: Instant,
}
impl Replacement {
    pub fn poll(&mut self, opens: &mut Opens) -> Handoff {
        let found = handover::windows_of(&self.path)
            .into_iter()
            .find(|&(_, pid)| pid == self.child.id());
        let state = reopen::await_frame(
            self.began.elapsed().as_millis() as u64,
            found.is_some(),
            found.is_some_and(|(w, _)| peer::held_off(w)),
            matches!(self.child.try_wait(), Ok(Some(_))),
        );
        if state == Handoff::Close
            && !opens
                .forward(|a| peer::to_an_open_one(&self.path, a.page.as_deref(), a.row.as_deref()))
        {
            return Handoff::Hold(50);
        }
        state
    }
}

/// One pass of the window that waits for the new one. It takes no input, and what comes for it stays in the line should it
/// go on; but it is drawn, or its light would stand still. How long until it moves again.
pub(super) fn hold(
    window: &Window,
    surface: &Surface<'_>,
    canvas: &mut Canvas,
    s: &mut Scene,
    mail: &RefCell<Mail>,
) -> Drawn<Duration> {
    let mut mail = mail.borrow_mut();
    let before = mail.0.len();
    mail.0.retain(|event| *event != Event::Paint);
    if mail.0.len() != before {
        s.shell.tree.change_all(Change::Look);
    }
    drop(mail);
    let seen = window.seen();
    if s.damage(seen) && seen && surface.paint(canvas, s)? == Shown::Yes {
        window.drawn();
    }
    Ok(match s.clock.take_pace() {
        Pace::Frame if seen => Duration::from_millis(16),
        Pace::Breath if seen => car_ui::clock::BREATH,
        _ => Duration::MAX,
    })
}

pub(super) fn battery(quiet: &mut Quiet, clock: &Clock, on: bool) {
    if quiet.battery_saver == on {
        return;
    }
    quiet.battery_saver = on;
    clock.set_motion(Motion::of(*quiet));
}

#[cfg(test)]
mod changes;
#[cfg(test)]
mod tests {
    use super::*;
    use car_ui::theme::Design;
    #[test]
    fn mend_motion_follows_saved_settings_without_reopening() {
        let theme = Theme::new(Appearance::Light, Design::Soft, None);
        let mut f = Follow::new(
            &Request::default(),
            &theme,
            Pixels::new(2, 2, 800, 420),
            &Data::new(),
        );
        let mut map = Map::new();
        let mut quiet = Quiet::default();
        let clock = Clock::new(Motion::All);
        for (on, expected) in [(true, Motion::Nothing), (false, Motion::All)] {
            map.insert("reduce_motion".into(), Value::Bool(on));
            f.remember(&map, false, &theme);
            f.motion(&mut quiet, &clock);
            assert_eq!(clock.motion(), expected);
            assert!(!f.needed());
        }
    }
    #[test]
    fn only_a_new_look_retries_an_early_exit() {
        let light = Theme::new(Appearance::Light, Design::Soft, None);
        let dark = Theme::new(Appearance::Dark, Design::Soft, None);
        let mut f = Follow::new(
            &Request::default(),
            &light,
            Pixels::new(2, 2, 800, 420),
            &Data::new(),
        );
        let mut map = Map::new();
        f.remember(&map, true, &dark);
        f.check.disabled = true;
        assert!(!f.needed());
        f.check.disabled = false;
        assert!(f.needed());
        f.resume();
        f.remember(&map, false, &dark);
        assert!(!f.needed());
        map.insert("interface_language".into(), Value::from("ko"));
        f.remember(&map, false, &dark);
        assert!(f.needed());
    }

    #[test]
    fn text_size_waits_for_both_the_edit_and_the_dialog() {
        let theme = Theme::new(Appearance::Dark, Design::Classic, None);
        let mut f = Follow::new(
            &Request::default(),
            &theme,
            Pixels::new(3, 4, 800, 420),
            &Data::new(),
        );
        f.text_changed(1., 1.5);
        f.edits(true);
        assert!(f.deferred_note());
        assert!(!f.needed());
        f.edits(false);
        assert!(!f.deferred_note());
        f.check.disabled = true;
        assert!(!f.needed());
        f.check.disabled = false;
        assert!(f.needed());
        assert_eq!(f.next.bounds, Some(Pixels::new(3, 4, 1200, 630)));
        assert!(!f.needed())
    }
    #[test]
    fn late_english_adopts_preference_and_other_words_wait_for_their_locale() {
        let theme = Theme::new(Appearance::Dark, Design::Classic, None);
        let mut d = Data::new();
        let mut f = Follow::new(&Request::default(), &theme, Pixels::new(0, 0, 800, 420), &d);
        d.complete(Read::Strings, crate::data::tests::golden("strings"), 1);
        let words = d.words.as_mut().unwrap();
        words
            .strings
            .insert("status.loading".into(), "fixture".into());
        f.late_words(&d);
        assert_eq!(d.word("en", "status.loading"), "fixture");
        assert_ne!(d.word("ko", "status.loading"), "fixture");
        f.remember(&Map::new(), true, &theme);
        assert!(!f.needed());
        assert!(!f.check.late);
    }
    #[test]
    fn a_late_non_english_answer_gets_one_extra_chance() {
        let light = Theme::new(Appearance::Light, Design::Soft, None);
        for late_words in [false, true] {
            let mut data = Data::new();
            let request = Request {
                generation: 2,
                late_words,
                ..Request::default()
            };
            let mut f = Follow::new(&request, &light, Pixels::new(2, 2, 800, 420), &data);
            f.remember(&Map::new(), true, &light);
            assert!(!f.needed());
            data.words = car_surface::wire::Strings::read(car_machine::json::from_slice(br#"{"ok":true,"language":"ko","strings":{},"preference":"system","system_language":"en","endonyms":{}}"#).unwrap());
            f.late_words(&data);
            assert_eq!(f.needed(), !late_words);
        }
    }
    #[test]
    fn the_updates_record_says_a_stuck_window_is_and_never_speaks_of_late_words() {
        let theme = Theme::new(Appearance::Dark, Design::Classic, None);
        let request = Request {
            page: Some("history".into()),
            generation: 4,
            ..Request::default()
        };
        let mut data = Data::new();
        let mut f = Follow::new(&request, &theme, Pixels::new(3, 4, 800, 420), &data);
        f.check.late = true;
        let edition = |_: &Request| vec!["--page=advanced".to_owned()];
        let free = f.recorded(edition, &data);
        assert_eq!(
            free,
            "--page=advanced --page=history --bounds=3,4,800,420 --theme=system --design=soft --reopened=1"
        );
        data.stuck = Some("a host app".into());
        let stuck = f.recorded(edition, &data);
        assert_eq!(stuck, format!("{free} --outside"));
        let args: Vec<_> = stuck.split(' ').map(String::from).collect();
        let started = crate::start::outside(
            &args,
            false,
            || Some("a host app".into()),
            |_| panic!("tried to leave a second time"),
        );
        assert_eq!(started, View::Stuck("a host app".into()));
    }
}
