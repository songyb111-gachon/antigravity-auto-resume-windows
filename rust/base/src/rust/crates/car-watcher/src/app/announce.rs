//! App's notice routes: what a notice's route needs, the watcher's own notice queue, and the announce the engine's
//! notifier calls - each read from the settings in force when a notice is shown.

use super::*;

impl App {
    /// What a notice's route needs: the settings in force, the plug, the state folder and the card inbox.
    pub(super) fn route(&self) -> crate::notices::Route {
        crate::notices::Route {
            settings: Arc::clone(&self.shared_settings),
            plug: Arc::clone(&self.plug),
            state_dir: self.paths.state_dir.clone(),
            events: Arc::clone(&self.events),
        }
    }

    /// `_watcher_notice`'s queue and route.
    pub(super) fn watcher_notices(&self) -> Arc<crate::notices::WatcherNotices> {
        Arc::clone(self.watcher_notices.get_or_init(|| {
            let log = self.log.clone();
            Arc::new(crate::notices::WatcherNotices::new(
                self.route(),
                Arc::new(move |line: &str| log.info(line)),
            ))
        }))
    }

    /// `_notifier(source)`'s announce (`App._deliver` included): read from the settings in force on every event, built
    /// into one Notice and shown by exactly one route: the card where the host attached its stack and this PC's
    /// presence probes allow it (`notices::Route::deliver`), else the toast.
    pub(super) fn announce(&self) -> crate::join::Announce {
        let route = self.route();
        Arc::new(
            move |event: &str, detail: &Map, identity: &dyn Fn() -> Value| {
                let values = route.values();
                let fail = |class: &'static str| Fault::named(class, "");
                if !car_policy::settings::notification_enabled(&values, event).map_err(fail)? {
                    return Ok(false);
                }
                let identity = identity();
                let field = |key: &str| match &values {
                    Value::Object(map) => map.get(key).cloned().unwrap_or(Value::Null),
                    _ => Value::Null,
                };
                let sound = event == car_policy::classify::vocab_gen::needsyou::EVENT
                    && matches!(
                        field(car_policy::classify::vocab_gen::needsyou::SOUND_FIELD),
                        Value::Bool(true)
                    );
                let locale = match &values {
                    Value::Object(settings) => crate::surface::language(settings),
                    _ => crate::surface::language(&Map::new()),
                };
                let clock = crate::notices::local_clock();
                let speech = car_surface::speech::Speech::new(locale, clock.as_ref());
                let stay = Value::Array(
                    car_policy::settings::notice_kinds::chosen(&values)
                        .into_iter()
                        .map(Value::from)
                        .collect(),
                );
                let built = car_surface::notifier::build(
                    &speech,
                    &Value::from(event),
                    &Value::Object(detail.clone()),
                    &identity,
                    sound,
                    car_surface::notifier::click_destination(&values, route.events.clicks().chat()),
                    &stay,
                )
                .map_err(fail)?;
                let Some(built) = built else {
                    return Ok(false);
                };
                let notice = car_surface::notifier::with_open_codex(
                    &built,
                    route.events.clicks().open_codex(),
                )
                .map_err(fail)?;
                let setting = crate::notices::card_setting(&values);
                let shown = route.deliver(&notice, detail, true, &setting)?;
                Ok(shown)
            },
        )
    }
}

impl App {
    /// `_edition_notices(added)`: the plug's notices, each shown once in this watcher's life.
    pub(super) fn edition_notices(&mut self, added: &car_policy::plug::Answer<Value>) -> Res<()> {
        let notices = self.watcher_notices();
        let now = crate::clock::wall();
        let mut notice = |event: &str, detail: Map| -> Res<bool> {
            if !car_policy::settings::notification_enabled(
                &Value::Object(self.settings.clone()),
                crate::notices::governing(event),
            )
            .unwrap_or(false)
                || (event == "near_limit"
                    && crate::watchloop::all_wait::quiet_now(
                        &Value::Object(self.stored.clone()),
                        &self.managed,
                        now,
                    ))
            {
                return Ok(false);
            }
            notices.notice(event, detail, false)
        };
        self.notices.offer(added, now, &mut notice)
    }
}

impl App {
    pub(super) fn offer_surface(&mut self, store: &Store) {
        let _ = crate::fail::guarded(|| {
            if self.plug.is_null() {
                return Ok(());
            }
            let snapshot = StoreTray(store).snapshot()?;
            let added = self
                .plug
                .surface(car_policy::plug::Surface::Tray, &snapshot);
            self.edition_notices(&added)
        });
    }

    #[doc(hidden)]
    pub fn harness_show_watcher_notice(&self, event: &str, detail: &Map, last: bool) -> Res<bool> {
        self.route().watcher_notice(event, detail, last)
    }
}
