//! The occasions window_anchor holds open: a passing failure or a full weekly window, tried again while its span lasts.

use super::*;

/// How many looks slept through may each give one reset another [`SLOT_GRACE`], so that a reset whose usage never reads
/// ends whatever the PC's days are like - and under a poll of an hour, where every look comes this late.
const LATE_LOOKS: u8 = 8;

impl WindowAnchor {
    /// `_past_weekly(why, reading, now)`.
    pub(super) fn past_weekly(&self, why: &str, reading: &Value, now: f64) -> Answer<Option<f64>> {
        let windows = match reading {
            Value::Object(_) => field(reading, "windows").clone(),
            other if !car_machine::pyval::truthy(other) => Value::Null,
            _ => return Err(Raised::new("AttributeError")),
        };
        let (_five, weekly) = windows_of(&windows).map_err(Raised::new)?;
        let reset = weekly
            .as_ref()
            .map_or(Value::Null, |weekly| field(weekly, "reset_at").clone());
        Ok(match int_value(&reset) {
            Some(reset) if why == RESET && (reset as f64) > now => {
                Some((reset + WINDOW_SECONDS) as f64)
            }
            _ => None,
        })
    }

    /// `_skip(why, occurrence, reason, until)`.
    pub(super) fn skip(
        &self,
        why: &'static str,
        occurrence: i64,
        reason: &'static str,
        until: Option<f64>,
    ) -> Answer<()> {
        let until = if reason == "ceiling" && why == RESET {
            Some((occurrence + DAY) as f64)
        } else {
            until
        };
        if (why == SLOT || why == RESET) && (PASSING.contains(&reason) || until.is_some()) {
            return self.held(why, occurrence, reason, until);
        }
        self.done(why, occurrence);
        self.count(skip_word(reason));
        Ok(())
    }

    fn strftime(&self, at: f64) -> Answer<String> {
        let moment = self
            .inner
            .local
            .localtime(super::whole(at).map_err(Raised::new)? as f64)
            .map_err(Raised::new)?;
        Ok(format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            moment.year, moment.mon, moment.mday, moment.hour, moment.min
        ))
    }

    /// The next look an earlier watcher process left stamped, or None once this process has told its own. The wait for
    /// the weekly window is this process's memory alone, so a watcher started again in the middle of it knows nothing of
    /// it until it reads usage - and where that first look failed (a PC just started, no Codex yet), the span counted from
    /// the old reset was over at once and the chain ended: nothing started at the weekly reset. v0.6.26 had this too.
    fn left_look(&self) -> Option<i64> {
        if self.memory().shown_next != Told2::NotTold {
            return None;
        }
        int_value(&self.stamped(OptionKey::AnchorNextLook).ok()?).filter(|look| *look >= 1)
    }

    /// A reset's look that was due more than [`SLOT_GRACE`] ago: the PC slept through it (or its clock jumped), so what it
    /// would have found is not known. [`LATE_LOOKS`] of them count.
    fn looked_late(why: &str, held: &Held, now: f64) -> bool {
        why == RESET
            && held.late < LATE_LOOKS
            && held.until != f64::INFINITY
            && now - held.next >= SLOT_GRACE as f64
    }

    /// `_span_over(now)`: the occasions held open whose span is over. One whose last look the PC slept through is looked
    /// at once more before it ends, while it is still the reset to start after (v0.6.28).
    pub(super) fn span_over(&self, now: f64) -> Vec<(&'static str, i64)> {
        let mut over: Vec<((&'static str, i64), bool)> = self
            .memory()
            .held_open
            .iter()
            .filter(|(_, held)| now >= held.until)
            .map(|(occasion, held)| (*occasion, Self::looked_late(occasion.0, held, now)))
            .collect();
        if over.iter().any(|(_, late)| *late) {
            let due = self.reset_open(now);
            over.retain(|((_, at), late)| !(*late && due == Some(*at)));
        }
        over.into_iter().map(|(occasion, _)| occasion).collect()
    }

    /// The reset seen that a start is still due after, by the stamps and the options as they are now.
    fn reset_open(&self, now: f64) -> Option<i64> {
        let options = self.options().ok()?;
        let seen = self.stamped(OptionKey::AnchorSeenReset).ok()?;
        let done = self.stamped(OptionKey::AnchorResetDone).ok()?;
        reset_due(&options, now, &seen, &done).ok()?
    }

    /// `_held(why, occurrence, reason, longer)`: a passing failure, tried again in RETRY_EVERY while its span lasts.
    ///
    /// A reset whose usage could not be read is tried for at least [`SLOT_GRACE`] from the first look after a start or a
    /// sleep (v0.6.28): counted from the reset alone, the span of a PC that was off for more than five hours was over at
    /// that look, and one read that failed while Windows was still starting ended the chain. Any other failure (paused,
    /// signed out) is a state, not a start's bad moment, and ends there as before.
    fn held(
        &self,
        why: &'static str,
        occurrence: i64,
        reason: &'static str,
        longer: Option<f64>,
    ) -> Answer<()> {
        let now = self.now()?;
        let occasion = (why, occurrence);
        let span = if why == SLOT {
            SLOT_GRACE
        } else {
            WINDOW_SECONDS
        };
        let ceiling_wake = if reason == "ceiling" {
            Some(self.ceiling_frees(now))
        } else {
            None
        };
        let left = if why == RESET && longer.is_none() {
            self.left_look()
        } else {
            None
        };
        let unread = why == RESET && reason == UNREADABLE;
        let at_least = (now + SLOT_GRACE as f64).trunc();
        let (first, held) = {
            let mut memory = self.memory();
            let mut first = !memory.held_open.iter().any(|(known, _)| *known == occasion);
            if first {
                // An earlier process's wait goes on past its look as `past_weekly` has it: a window's length past the reset.
                let own = occurrence + span;
                let until = left.map_or(own, |look| {
                    own.max(look.saturating_add(WINDOW_SECONDS - RETRY_EVERY as i64))
                }) as f64;
                let until = if unread { until.max(at_least) } else { until };
                memory.held_open.push((
                    occasion,
                    Held {
                        next: 0.0,
                        until,
                        reason: String::new(),
                        weekly: false,
                        wake: None,
                        said_weekly: false,
                        left,
                        late: 0,
                    },
                ));
            }
            let held = &mut memory
                .held_open
                .iter_mut()
                .find(|(known, _)| *known == occasion)
                .expect("held")
                .1;
            if !first && unread && Self::looked_late(why, held, now) && held.until < at_least {
                held.until = at_least;
                held.late += 1;
                first = true; // said again, with its new end
            }
            held.next = now + RETRY_EVERY;
            held.reason = reason.to_owned();
            if let Some(longer) = longer {
                held.until = longer;
            }
            let weekly = reason == "weekly" && longer.is_some();
            if weekly {
                let longer = longer.unwrap_or(0.0);
                held.next = held.next.max(longer - WINDOW_SECONDS as f64 + RETRY_EVERY);
            }
            held.weekly = weekly;
            if longer.is_some() || held.left.is_some_and(|look| look as f64 <= now) {
                held.left = None; // what this process read itself says it now, or the look has come
            }
            if reason == "ceiling" {
                if held.wake.is_none() {
                    held.wake = ceiling_wake;
                }
            } else {
                held.wake = None;
            }
            (first, held.clone())
        };
        if now >= held.until {
            return self.span_ended(occasion, now);
        }
        self.show_next();
        if held.weekly && !held.said_weekly {
            if let Some((_, kept)) = self
                .memory()
                .held_open
                .iter_mut()
                .find(|(known, _)| *known == occasion)
            {
                kept.said_weekly = true;
            }
            let line = format!(
                "the weekly limit is reached; looking again once it resets, at {}",
                self.strftime(held.next)?
            );
            self.say(&line);
            self.unstamp(OptionKey::AnchorStoppedAt);
            self.show_retry();
        } else if first && !held.weekly {
            let line = format!(
                "could not start the window now ({reason}); trying again every {} minutes until {}",
                RETRY_EVERY as i64 / 60,
                self.strftime(held.until)?
            );
            self.say(&line);
            self.unstamp(OptionKey::AnchorStoppedAt);
            self.show_retry();
        }
        Ok(())
    }

    /// `_span_ended(occasion, now)`: done, and its one journal line.
    pub(super) fn span_ended(&self, occasion: (&'static str, i64), now: f64) -> Answer<()> {
        let reason = self
            .memory()
            .held_open
            .iter()
            .find(|(known, _)| *known == occasion)
            .map(|(_, held)| held.reason.clone())
            .ok_or_else(|| Raised::new("KeyError"))?;
        let kept = self.done(occasion.0, occasion.1);
        self.count(skip_word(&reason));
        let whole = super::whole(now).map_err(Raised::new)?;
        self.stamp(OptionKey::AnchorStoppedAt, whole.max(1));
        if kept != Some(true) {
            self.memory().held_open.push((
                occasion,
                Held {
                    next: f64::INFINITY,
                    until: f64::INFINITY,
                    reason,
                    weekly: false,
                    wake: None,
                    said_weekly: false,
                    left: None,
                    late: 0,
                },
            ));
        }
        Ok(())
    }

    /// `_done(why, occurrence)`: what `_stamp` answered, True where there was nothing to stamp.
    pub(super) fn done(&self, why: &str, occurrence: i64) -> Option<bool> {
        self.memory()
            .held_open
            .retain(|((known, at), _)| !(*known == why && *at == occurrence));
        self.show_retry();
        let option = match why {
            SLOT => Some(OptionKey::AnchorSlotDone),
            RESET => Some(OptionKey::AnchorResetDone),
            _ => None,
        };
        match option {
            Some(option) if occurrence >= 1 => self.stamp(option, occurrence),
            _ => Some(true),
        }
    }

    /// `_show_retry()`: its card's "trying again until".
    pub(super) fn show_retry(&self) {
        self.show_next();
        let until = {
            let memory = self.memory();
            memory
                .held_open
                .iter()
                .filter(|(_, held)| held.until != f64::INFINITY && !held.weekly)
                .map(|(_, held)| held.until)
                .fold(None, |most: Option<f64>, until| {
                    Some(most.map_or(until, |most| most.max(until)))
                })
                .map(|until| until.trunc() as i64)
        };
        if self.memory().shown == Told2::Told(until) {
            return;
        }
        self.memory().shown = Told2::Told(until);
        match until {
            None => self.unstamp(OptionKey::AnchorRetryUntil),
            Some(until) => {
                self.stamp(OptionKey::AnchorRetryUntil, until);
            }
        }
    }

    /// `_ceiling_frees(now)`: when its ceiling of starts a day lets a start go again, or None.
    fn ceiling_frees(&self, now: f64) -> Option<i64> {
        // `except Exception: return None` - a panic too (D15).
        car_machine::caught::catch(|| self.ceiling_frees_read(now))
            .ok()
            .flatten()
    }

    fn ceiling_frees_read(&self, now: f64) -> Option<i64> {
        let most = per_day();
        let bound = self.bound().ok()?;
        let full = |at: i64| -> Option<bool> {
            let made = bound
                .with(|scoped| {
                    scoped.counted_since(&word("started"), &Value::Int((at - DAY).into()))
                })?
                .ok()?;
            Some(made >= most)
        };
        let whole = now.trunc() as i64;
        let (mut low, mut high) = (whole, whole + DAY);
        if full(high)? {
            return None;
        }
        while high - low > 60 {
            let middle = (low + high).div_euclid(2);
            if full(middle)? {
                low = middle;
            } else {
                high = middle;
            }
        }
        Some(high)
    }

    /// `_show_next()`: the next look of an occasion held open, stamped for wake_for_reset.
    fn show_next(&self) {
        let found = {
            let memory = self.memory();
            memory
                .held_open
                .iter()
                .filter_map(|(_, held)| {
                    if held.weekly {
                        Some(held.next)
                    } else {
                        held.wake.flatten().or(held.left).map(|at| at as f64)
                    }
                })
                .filter(|at| *at != f64::INFINITY && !at.is_nan())
                .fold(None, |least: Option<f64>, at| {
                    Some(least.map_or(at, |least| least.min(at)))
                })
                .map(|at| at.trunc() as i64)
        };
        if self.memory().shown_next == Told2::Told(found) {
            return;
        }
        self.memory().shown_next = Told2::Told(found);
        match found {
            None => self.unstamp(OptionKey::AnchorNextLook),
            Some(at) => {
                self.stamp(OptionKey::AnchorNextLook, at);
            }
        }
    }
}
