use super::*;

struct Changed;
impl HomeBackend for Changed {
    fn app_identity(&mut self) -> Res<Value> {
        Ok(Value::Null)
    }
    fn refresh(&mut self, _: f64, rebuild: &mut dyn FnMut() -> Res<()>) -> Res<()> {
        rebuild()
    }
}

#[test]
fn removal_during_local_retry_finishes_observation_without_sending() {
    let w = World::new("retiring-local", &|_, _, _| Arc::new(Guarded::null()));
    let b = Side::at(&w.store.state_dir.join("extra"), BASE);
    let c = Side::at(&w.store.state_dir.join("neighbor"), BASE);
    let mut app = app(&b);
    app.neighbor = Some(&c);
    app.settings.0.push(c.codex());
    let mut homes = Homes::new();
    let thread = limit(&b, 1, BASE + 60.);
    homes.sync(&mut app, &w.store).unwrap();
    assert_eq!(homes.runs.len(), 2);
    let key = folder_key(&b.codex());
    let run = homes.runs.iter_mut().find(|r| r.key == key).unwrap();
    run.engine.tick().unwrap();
    b.clock.turn(130.);
    run.engine.tick().unwrap();
    run.engine.watch().unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "turn_started");
    run.backend = Box::new(Changed);
    app.fail_rebuild = true;
    homes.sync(&mut app, &w.store).unwrap();
    app.fail_rebuild = false;
    app.settings.0.remove(0);
    b.clock.turn(5.);
    homes.sync(&mut app, &w.store).unwrap();
    assert!(homes.runs.iter().any(|r| r.key == key && r.retiring));
    let mut ticks = 0;
    homes
        .tick(&mut app, &mut |_, _| {
            ticks += 1;
            Ok(())
        })
        .unwrap();
    assert_eq!(ticks, 1);
    assert_eq!(field(&w.store, &thread, "state"), "turn_started");
    limit(&b, 2, BASE + 140.);
    b.clock.turn(90.);
    homes.sync(&mut app, &w.store).unwrap();
    homes.tick(&mut app, &mut |_, _| Ok(())).unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "turn_completed");
    b.clock.turn(65.);
    homes.sync(&mut app, &w.store).unwrap();
    homes.tick(&mut app, &mut |_, _| Ok(())).unwrap();
    assert_eq!(field(&w.store, &thread, "state"), "recovered");
    assert_eq!(b.sim.sends.load(Ordering::SeqCst), 1);
    homes.sync(&mut app, &w.store).unwrap();
    assert_eq!(homes.runs.len(), 1);
    assert_eq!(app.exits.get(), 1);
    app.settings.0.push(b.codex());
    b.clock.turn(65.);
    homes.sync(&mut app, &w.store).unwrap();
    assert!(homes.runs.iter().any(|r| r.key == key && !r.retiring));
    homes.close(&mut app);
}
