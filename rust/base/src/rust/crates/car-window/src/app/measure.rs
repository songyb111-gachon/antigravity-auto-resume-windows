//! Opening probe for the GUI-lock runner. No peer, real config, registry,
//! taskbar or process transport. Branch back out of open before ShowWindow.
use super::*;
use crate::bridge::Transport;
use car_platform::{ownnumbers, ownprocess};

const COUNT: usize = 300;
const FRAME: Duration = Duration::from_millis(16);
fn failure(step: &'static str) -> ui::DrawError {
    ui::DrawError { step, code: -1 }
}

pub(super) fn preferences() -> Preferences {
    Preferences {
        theme: car_ui::theme::Theme::new(Appearance::Light, car_ui::theme::Design::Soft, None),
        egg_day: None,
        reduced: false,
        text: TextSize::default(),
    }
}

pub fn opening(transport: impl Transport) -> Drawn<i32> {
    if std::env::var(car_brand::names::ENV_CAR_GUI_LOCKED).as_deref() != Ok("1")
        || std::env::args_os().len() != 1
    {
        return Ok(2);
    }
    let start = Instant::now();
    let created = ownnumbers::creation().ok_or(failure("process creation"))?;
    let before = SystemTime::now()
        .duration_since(UNIX_EPOCH + created)
        .map_err(|_| failure("creation time"))?;
    let probe = Probe {
        start,
        before,
        made: Duration::ZERO,
        font: Duration::ZERO,
    };
    let _aware = PerMonitor::enter();
    let client = Client::start(transport).map_err(|_| failure("canned client"))?;
    open(
        Path::new(""),
        Request::default(),
        &crate::plug::NoPlug,
        &View::Outside,
        None,
        Some((client, probe)),
        &mut None,
    )
}

pub(super) struct Probe {
    start: Instant,
    before: Duration,
    made: Duration,
    font: Duration,
}
/// Include the first text layout. Creating a typesetter alone can defer font selection.
pub(super) fn font_elapsed(probe: &mut Option<Probe>, start: Option<Instant>) {
    if let Some((p, start)) = probe.as_mut().zip(start) {
        p.font = start.elapsed();
    }
}

impl Probe {
    fn elapsed(&self) -> Duration {
        self.before + self.start.elapsed()
    }
    pub(super) fn offscreen(&self, screens: &Screens, mut at: Pixels) -> Drawn<Pixels> {
        at.x = screens
            .0
            .iter()
            .map(|m| m.whole.x)
            .min()
            .and_then(|x| x.checked_sub(at.w)?.checked_sub(128))
            .ok_or(failure("screen bounds"))?;
        Ok(at)
    }
    pub(super) fn made(&mut self, w: &Window, screens: &Screens) -> Drawn<()> {
        self.made = self.elapsed();
        let actual = w.place();
        if screens
            .0
            .iter()
            .any(|m| actual.x.saturating_add(actual.w) > m.whole.x)
        {
            return Err(failure("window moved on screen"));
        }
        Ok(())
    }
    pub(super) fn frames(
        self,
        client: &Client,
        data: &mut Data,
        surface: &mut Surface<'_>,
        canvas: &mut Canvas,
        s: &mut Scene,
    ) -> Drawn<i32> {
        if data.words.is_none() {
            return Err(failure("canned strings"));
        }
        let begin = Instant::now();
        let draw = |surface: &mut Surface<'_>,
                    canvas: &mut Canvas,
                    s: &mut Scene,
                    data: &Data|
         -> Drawn<()> {
            s.clock.tick(begin.elapsed());
            surface.contents(s, data);
            s.shell.tree.change_all(Change::Look);
            if surface.paint(canvas, s)? != Shown::Yes {
                return Err(failure("Present1 occluded"));
            }
            Ok(())
        };
        draw(surface, canvas, s, data)?;
        let first = self.elapsed();
        let mut snapshot = None;
        for _ in 0..8 {
            surface.book.flush(data, 0);
            let batch = data.drain();
            if batch.is_empty() {
                break;
            }
            for (read, call) in batch {
                let (tx, rx) = mpsc::channel();
                client
                    .ask(call, move |r| {
                        let _ = tx.send(r);
                    })
                    .map_err(|_| failure("submit canned reply"))?;
                let answer = rx
                    .recv_timeout(Duration::from_secs(5))
                    .map_err(|_| failure("canned reply"))?;
                if let Read::Page(id) = read {
                    surface.book.reply(id, answer, data);
                    continue;
                }
                data.complete(read, answer, 0);
                if read == Read::Settings {
                    data.editors_ready()
                }
                if read == Read::Dashboard && data.snapshot.is_some() {
                    surface.book.snapshot_changed(data);
                    let hero = heading(surface.locale, data, surface.plug);
                    if s.hero.version != hero.version || s.hero.edition != hero.edition {
                        surface.rebuild(s, data, hero);
                    } else {
                        s.update(hero)
                    }
                    draw(surface, canvas, s, data)?;
                    snapshot = Some(self.elapsed());
                }
            }
        }
        let snapshot = snapshot.ok_or(failure("no snapshot"))?;
        if data.settings.is_none() {
            return Err(failure("canned settings"));
        }
        let mut times = [Duration::ZERO; COUNT];
        for elapsed in &mut times {
            if let Going::Over(_) = events::pump() {
                return Err(failure("probe interrupted"));
            }
            // One frame at a time, as the window's own loop waits for the chain (Pace::Frame): frames handed over faster
            // than the card takes them make its driver keep about 30 MB of queue that the window never has.
            canvas.wait(1000);
            std::thread::sleep(FRAME);
            let start = Instant::now();
            draw(surface, canvas, s, data)?;
            *elapsed = start.elapsed();
        }
        let (p99, longest) = tail(&mut times);
        if canvas.ready().is_some() && !canvas.wait(5000) {
            return Err(failure("waiting for idle canvas"));
        }
        let (bytes, _) = ownprocess::memory().ok_or(failure("private bytes"))?;
        let ms = |d: Duration| d.as_secs_f64() * 1000.;
        println!(
            r#"{{"window_ms":{:.4},"font_ms":{:.4},"first_frame_ms":{:.4},"snapshot_ms":{:.4},"redraws":{},"longest_ms":{:.4},"p99_ms":{:.4},"private_bytes":{}}}"#,
            ms(self.made),
            ms(self.font),
            ms(first),
            ms(snapshot),
            COUNT,
            ms(longest),
            ms(p99),
            bytes
        );
        Ok(0)
    }
}
fn tail(times: &mut [Duration; COUNT]) -> (Duration, Duration) {
    times.sort_unstable();
    (times[(COUNT * 99).div_ceil(100) - 1], times[COUNT - 1])
}
#[test]
fn percentile_is_the_297th_full_redraw_in_increasing_order() {
    let mut times = std::array::from_fn(|i| Duration::from_micros((COUNT - i) as u64));
    assert_eq!(
        tail(&mut times),
        (Duration::from_micros(297), Duration::from_micros(300))
    );
}
