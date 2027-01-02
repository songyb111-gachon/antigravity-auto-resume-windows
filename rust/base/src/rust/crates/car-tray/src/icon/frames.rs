// The frame cache and the snapshot used to choose its next image.
#[derive(Default)]
struct Motion {
    frames: Option<IconFrames>,
    pending: Option<Receiver<Result<Built, &'static str>>>,
    retry: Option<Instant>,
    failures: u8,
    requested: Option<&'static str>,
    key: Option<(i64, [i64; 3])>,
    pace: Option<u32>,
    state: &'static str,
    moving: bool,
}
struct Built {
    frames: IconFrames,
    slow: bool,
}

impl Motion {
    fn needs_build(&self, now: Instant, look: Option<&str>) -> bool {
        if self.pending.is_some() {
            return false;
        }
        if let Some(at) = self.retry {
            return self.requested != look || (self.failures < 3 && now >= at);
        }
        self.frames
            .as_ref()
            .is_none_or(|f| f.look.as_deref() != look)
    }
    fn back_off(&mut self, actions: &Actions, line: String) {
        if self.failures == 0 {
            actions.log.write(line);
        }
        self.failures = self.failures.saturating_add(1);
        self.retry = Some(Instant::now() + Duration::from_secs(60));
    }
    fn build(&mut self, size: i32, look: Option<&'static str>, actions: &Actions) {
        if self.requested != look {
            self.requested = look;
            self.failures = 0;
            self.retry = None;
        }
        let (tx, rx) = mpsc::channel();
        let bell = actions.waker();
        let started = car_machine::stack::try_spawn_deep("car-frames", move || {
            let result = catch(|| {
                let start = Instant::now();
                let frames = IconFrames::new(size.into(), ICON_MOTION.at("tray_fine").i(), look)?;
                let slow =
                    start.elapsed().as_secs_f64() * 1000. > ICON_MOTION.at("build_budget_ms").f();
                Ok(Built { frames, slow })
            })
            .unwrap_or(Err("RuntimeError"));
            let _ = tx.send(result);
            bell.wake();
        });
        if started.is_ok() {
            self.pending = Some(rx)
        } else {
            self.back_off(actions, "tray motion unavailable (RuntimeError)".into());
        }
    }
    fn pixels(&mut self, elapsed: f64) -> Result<Option<Image>, &'static str> {
        let Some(frames) = &self.frames else {
            return Ok(None);
        };
        let state = Some(self.state);
        let (at, level) = icon_frame(state, elapsed, !self.moving, frames.fine)?;
        let colour = icon_level_colour(position_colour(state, at, frames.fine)?, level as f64)?;
        if self.key == Some((at, colour)) {
            return Ok(None);
        }
        let image =
            Image::new(frames.size as u32, &frames.compose(at, colour)?).ok_or("RuntimeError")?;
        self.key = Some((at, colour));
        Ok(Some(image))
    }
}

#[derive(Clone, Debug)]
pub struct Content {
    pub catalog: Value,
    pub locale: String,
    pub letters: String,
    pub edition: String,
    pub settings: Value,
    pub snapshot: Value,
}
impl Content {
    pub fn new(event: &Value) -> Self {
        let mut c = Self {
            catalog: Value::Null,
            locale: String::new(),
            letters: String::new(),
            edition: text(event, "edition").into(),
            settings: get(event, "settings").clone(),
            snapshot: Value::Object(Default::default()),
        };
        c.strings(event);
        c
    }
    pub fn strings(&mut self, e: &Value) {
        self.catalog = get(e, "strings").clone();
        self.locale = match text(e, "locale") {
            "" => "en",
            s => s,
        }
        .into();
        self.letters = text(e, "letters").into();
    }
    pub(crate) fn alerts(&self) -> (bool, bool) {
        let s = &self.snapshot;
        let failures = words::flag(s, "failures");
        let unseen = |key| failures && get(s, key) == &Value::Bool(true);
        (unseen("failure_unseen"), unseen("unconfirmed_unseen"))
    }
    pub fn shown(&self, failed: bool, unconfirmed: bool) -> Value {
        let mut map = if let Value::Object(m) = &self.snapshot {
            m.clone()
        } else {
            Default::default()
        };
        // Nothing has been read yet: whether the watcher is on is not known, which is not "a reading does not say".
        if map.is_empty() {
            map.insert(Str::new("unread"), true.into());
        }
        map.insert(Str::new("failed"), failed.into());
        map.insert(Str::new("unconfirmed"), unconfirmed.into());
        Value::Object(map)
    }
    pub fn reduced(&self) -> bool {
        get(&self.settings, "reduce_motion") == &Value::Bool(true) || !desktop::animations()
    }
}
