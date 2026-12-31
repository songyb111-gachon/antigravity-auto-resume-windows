//! No Installed runner, even on a malformed job.
use super::*;
use car_ui::render_job::Json;

struct Recording(std::cell::Cell<Option<Output>>);
impl Runner for Recording {
    fn root(&self) -> std::path::PathBuf {
        Default::default()
    }
    fn accounts(&self) -> bool {
        false
    }
    fn has_dashboard(&self) -> bool {
        false
    }
    fn open_dashboard(&self, _: Option<&str>) -> bool {
        false
    }
    fn listing(&self) -> Receiver<Output> {
        let (tx, rx) = mpsc::channel();
        if let Some(answer) = self.0.take() {
            let _ = tx.send(answer);
        }
        rx
    }
    fn install(&self, _: Request) -> runner::Install {
        Box::new(|_| Output::default())
    }
}

pub(crate) fn recorded(locale: &str, j: &Json) -> Option<Versions> {
    let listing = j["listing"].as_str().unwrap_or_default();
    let chosen = j["selected"].as_u64().and_then(|n| usize::try_from(n).ok());
    let mut v = Versions::new(locale, Box::new(Recording(Default::default())));
    if j["waiting"] == true {
        v.asked = true;
        return Some(v);
    }
    if let Some(phase) = j["phase"].as_str() {
        // The install's own pages are the setup window's, and its render job draws them.
        if phase != "confirm" {
            return None;
        }
        v.asked = true;
        v.catalog = Some(parse::listing(listing, 0).ok()?);
        v.chosen = chosen;
        v.selected()?;
        v.accounts = j["accounts"] == true;
        v.observe = j["observe_only"] == true;
        v.phase = Phase::Confirm;
    } else {
        v.runner = Box::new(Recording(
            Some(Output {
                end: End::Done(
                    j["code"]
                        .as_i64()
                        .and_then(|n| i32::try_from(n).ok())
                        .unwrap_or(0),
                ),
                printed: listing.into(),
                errors: String::new(),
            })
            .into(),
        ));
        v.preselect = chosen;
    }
    Some(v)
}
