use super::*;

#[derive(Debug, PartialEq)]
struct Wait {
    tick: f64,
    watch: Option<f64>,
}
impl Wait {
    fn new(remaining: f64) -> Self {
        Self {
            tick: remaining,
            watch: None,
        }
    }
    fn home(&mut self, timing: Option<(Option<f64>, f64)>, watching: bool) {
        let (tick, watch) = timing.unwrap_or((None, WATCH_SECONDS));
        if let Some(tick) = tick {
            self.tick = self.tick.min(tick);
        }
        if watching {
            self.watch = Some(self.watch.map_or(watch, |old| old.min(watch)));
        }
    }

    fn delay_tick(&self, elapsed: f64) -> f64 {
        // A failed tick may have stopped before this engine could move its deadline.
        self.tick.max(WAKE_COALESCE_SECONDS - elapsed)
    }

    fn include(&mut self, engine: &mut dyn TickEngine) -> Res<()> {
        let timing = engine.documented_wait();
        // Preserve the short circuit on the ordinary one-second watch.
        let needed =
            self.watch.is_none_or(|delay| delay > WATCH_SECONDS) && engine.watch_needed()?;
        self.home(timing, needed);
        Ok(())
    }
}

/// `_between_ticks(stop, wake, engine, interval, last_tick)`: 'stop', 'wake' or None.
pub(super) fn between_ticks(
    world: &mut dyn World,
    state: &mut Loop,
    wake: bool,
    mut engine: Option<&mut Box<dyn TickEngine>>,
    interval: f64,
    last_tick: f64,
) -> Fired {
    let deadline = world.monotonic() + interval;
    loop {
        let line_due = world.numbers();
        let remaining = deadline - world.monotonic();
        if remaining <= 0.0 {
            return Fired::Timeout;
        }
        let mut wait = Wait::new(remaining);
        if guarded(|| {
            if let Some(engine) = engine.as_deref_mut() {
                wait.include(engine.as_mut())?;
            }
            for run in &mut state.homes.runs {
                wait.include(run.engine.as_mut())?;
            }
            Ok(())
        })
        .is_err()
        {
            wait.watch = None;
        }
        if wait.tick < remaining {
            wait.tick = wait
                .delay_tick(world.monotonic() - last_tick)
                .min(remaining);
        }
        if wait.tick <= 0. {
            return Fired::Timeout;
        }
        // A number line cuts a long wait, then the original deadline still applies.
        let cut = line_due.filter(|due| wait.watch.is_none() && *due < wait.tick);
        let delay = wait.watch.map_or_else(
            || cut.unwrap_or(wait.tick),
            |seconds| seconds.min(wait.tick),
        );
        let fired = world.wait_for(wake, delay);
        if fired == Fired::Stop {
            return Fired::Stop;
        }
        if fired == Fired::Wake {
            crate::numbers::COUNTS.ran(crate::numbers::Work::Wake);
            let gap = WAKE_COALESCE_SECONDS - (world.monotonic() - last_tick);
            if gap > 0.0 && world.wait_for(false, gap) == Fired::Stop {
                return Fired::Stop;
            }
            return Fired::Wake;
        }
        if cut.is_some() {
            continue;
        }
        if wait.watch.is_none() {
            return Fired::Timeout;
        }
        if let Some(engine) = engine.as_deref_mut()
            && let Err(failed) = guarded(|| engine.watch())
        {
            world.record_failure("watch", &failed);
        }
        state.homes.watch(world);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_overdue_home_cannot_spin_after_a_failed_tick() {
        let mut wait = Wait::new(600.);
        wait.home(Some((Some(0.), 0.)), false);
        assert_eq!(wait.delay_tick(0.), WAKE_COALESCE_SECONDS);
        assert_eq!(wait.delay_tick(10.), 0.);
    }

    #[test]
    fn healthy_home_keeps_its_tick_and_one_second_watch() {
        let mut wait = Wait::new(600.);
        wait.home(None, false);
        assert_eq!(
            wait,
            Wait {
                tick: 600.,
                watch: None
            }
        );
        wait.home(None, true);
        assert_eq!(
            wait,
            Wait {
                tick: 600.,
                watch: Some(1.)
            }
        );
    }

    #[test]
    fn a_minute_deadline_cuts_only_a_longer_poll() {
        let mut wait = Wait::new(600.);
        wait.home(Some((Some(60.), 5.)), false);
        assert_eq!(
            wait,
            Wait {
                tick: 60.,
                watch: None
            }
        );
        let mut wait = Wait::new(10.);
        wait.home(Some((Some(60.), 5.)), false);
        assert_eq!(
            wait,
            Wait {
                tick: 10.,
                watch: None
            }
        );
    }

    #[test]
    fn a_queue_uses_five_seconds_only_while_watched() {
        let mut wait = Wait::new(600.);
        wait.home(Some((None, 5.)), false);
        assert_eq!(
            wait,
            Wait {
                tick: 600.,
                watch: None
            }
        );
        wait.home(Some((None, 5.)), true);
        assert_eq!(
            wait,
            Wait {
                tick: 600.,
                watch: Some(5.)
            }
        );
        wait.home(None, true);
        assert_eq!(
            wait,
            Wait {
                tick: 600.,
                watch: Some(1.)
            }
        );
    }

    #[test]
    fn the_first_deadline_wins_across_homes() {
        let mut wait = Wait::new(600.);
        wait.home(Some((Some(24.), 3.)), true);
        wait.home(Some((Some(9.), 4.)), true);
        assert_eq!(
            wait,
            Wait {
                tick: 9.,
                watch: Some(3.)
            }
        );
    }
}
