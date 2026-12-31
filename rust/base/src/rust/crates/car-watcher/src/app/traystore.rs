//! The state as the icon's snapshot reads it.

use super::*;

/// car-store's `Store` as the icon's snapshot reads it (`ui/tray/model.py`'s `store`).
pub(super) struct StoreTray<'a>(pub(super) &'a Store);

impl car_surface::seam::TrayStore for StoreTray<'_> {
    fn pending(&self) -> car_machine::pyval::Py<Vec<Value>> {
        Ok(self
            .0
            .pending()
            .map_err(|error| error.class())?
            .into_iter()
            .map(Value::Object)
            .collect())
    }
    fn disabled_threads(&self) -> car_machine::pyval::Py<Vec<Value>> {
        self.0.disabled_threads().map_err(|error| error.class())
    }
    fn settings(&self) -> car_machine::pyval::Py<Value> {
        Ok(Value::Object(
            self.0
                .settings_facts()
                .map_err(|error| error.class())?
                .into_row(),
        ))
    }
    fn failure_marks(&self) -> car_machine::pyval::Py<Value> {
        Ok(Value::Object(
            self.0.failure_marks().map_err(|error| error.class())?,
        ))
    }
}

impl StoreTray<'_> {
    pub(super) fn snapshot(&self) -> Res<Value> {
        car_surface::tray::model::Counts::read(self)
            .map(|counts| counts.to_value())
            .map_err(|class| Fault::named(class, ""))
    }
}

fn publish(
    popup: &crate::surface::Popup,
    events: &Events,
    before: u64,
    read: impl FnOnce() -> Res<()>,
) {
    if crate::fail::guarded(read).is_err() {
        crate::surface::unavailable(popup, events, before);
    }
}

#[test]
fn tray_early_failure_replaces_even_the_first_popup_read() {
    let popup = crate::surface::new_popup();
    let events = Events::new();
    for first in [true, false] {
        {
            let mut shared = crate::surface::held(&popup);
            shared.adopt(&crate::surface::catalog());
            if !first {
                shared.model.read_failed = false;
                shared.snapshot = Some(Map::from([("waiting".into(), 1.into())]));
            }
        }
        publish(&popup, &events, 0, || Err(Fault::named("StoreError", "")));
        let Some(Value::Object(event)) = &events.next(std::time::Duration::ZERO) else {
            panic!("unavailable event missing")
        };
        let Some(Value::Object(s)) = event.get("snapshot") else {
            panic!()
        };
        assert_eq!(s.get("unavailable"), Some(&true.into()));
        assert!(!s.contains_key("waiting"));
        let Some(Value::Object(view)) = event.get("popup") else {
            panic!()
        };
        assert_eq!(view.get("menus"), Some(&Value::Array(vec![])));
        assert!(crate::surface::held(&popup).model.read_failed);
    }
}

impl App {
    pub(super) fn update_surfaces(&mut self, store: &Store, blocked: bool, wait: Value) {
        // Nothing waits for the host's word: one that says later that no icon came up is asked again at the next look.
        if self.tray && !self.events.tray_requested() {
            self.stop_tray();
            return self.edition_surface(store);
        }
        // With the icon off at startup, the host is listening but no surfaces exist yet.
        if self.events.hosted && !self.tray {
            if self.events.tray_can_start() {
                self.start_tray();
            }
            if !self.tray {
                return self.edition_surface(store);
            }
        }
        crate::surface::refresh_words(&self.popup, &mut self.pending_words, &self.events);
        self.tick_snapshot(store, blocked, wait);
    }
    pub(super) fn tick_snapshot(&mut self, store: &Store, blocked: bool, wait: Value) {
        let before = self.acted.count();
        publish(&self.popup.clone(), &self.events.clone(), before, || {
            let look = self.tray_control.look(store)?;
            let snapshot = car_surface::tray::model::Counts::try_of(
                &look.pending,
                look.disabled.as_ref().map_err(|_| "StoreError"),
                car_machine::lax::Lax::Typed(look.settings.enabled),
                &look.marks,
            )
            .map_err(|class| Fault::named(class, ""))?
            .to_value();
            let mut snapshot = snapshot.into_object().unwrap_or_default();
            // P10: what the edition's plug adds to what the icon draws from, under its one key.
            let added = self.plug.surface(
                car_policy::plug::Surface::Tray,
                &Value::Object(snapshot.clone()),
            );
            if let car_policy::plug::Answer::Is(found) = &added {
                snapshot.insert(car_policy::plug::EXTRA.into(), found.clone());
            }
            self.edition_notices(&added)?;
            snapshot.insert("blocked".into(), Value::Bool(blocked));
            // What the icon asked its control layer, and the popup's read and view (the host computes neither).
            let control = &self.tray_control;
            crate::surface::icon_answers(control, &mut snapshot);
            let now = crate::clock::wall();
            if let Value::Object(cell) = &wait
                && let Some(line) = car_surface::all_wait::line(
                    crate::surface::language(&self.settings),
                    cell,
                    now as i64,
                )
            {
                snapshot.insert("all_wait".into(), Value::from(line.joined()));
            }
            let source = crate::surface::names(&*self.host, &self.paths.split_chains_file);
            // REVRACE F3: not behind a click's store writes - that click sends the snapshot this tick skips.
            crate::surface::tick_view(
                &self.popup,
                crate::surface::ControlPopup { control, source },
                (store, &look),
                before,
                snapshot,
                now,
                &self.events,
            );
            Ok(())
        });
    }
}
