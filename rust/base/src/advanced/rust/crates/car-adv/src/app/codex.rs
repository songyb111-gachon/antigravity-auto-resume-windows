//! Codex keeps the original, lazy installation, including its private receipt formats.
use super::*;
use crate::codex::{headless, inuse};
use crate::plug::{MakeOptions, OsSource};
use std::sync::atomic::Ordering;

struct Codex<F> {
    options: F,
    os: Option<OsSource>,
}

pub(crate) fn native(options: MakeOptions, os: OsSource) -> Arc<dyn Installation> {
    asked();
    Arc::new(Codex {
        options,
        os: Some(os),
    })
}

/// A caller that already constructed its Options cannot be asked to make them again.
pub(crate) fn codex() -> Arc<dyn Parts> {
    asked();
    Arc::new(Codex {
        options: (),
        os: None,
    })
}

impl Installation for Codex<MakeOptions> {
    fn options(self: Arc<Self>, _paths: &Paths) -> crate::runtime::Options {
        asked();
        (self.options)()
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static QUESTIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn asked() {
    #[cfg(test)]
    QUESTIONS.with(|count| count.set(count.get() + 1));
}

impl<F: Send + Sync> Parts for Codex<F> {
    fn surface(
        &self,
        runtime: &Runtime,
        name: Surface,
        facts: &Value,
    ) -> Result<Option<Value>, HookFailed> {
        asked();
        crate::surfaces::answer(runtime, name, facts).map_err(|_| HookFailed)
    }

    fn tell(&self, paths: &Paths, exe: &str, home: &str) -> Result<(), HookFailed> {
        asked();
        let os = self.os.as_ref().ok_or(HookFailed)?();
        inuse::tell(&paths.home, exe, home, &os).map_err(|_| HookFailed)
    }

    fn elsewhere(&self, paths: &Paths) -> BTreeSet<String> {
        asked();
        inuse::elsewhere(Some(&paths.home))
    }

    fn permits_resubmission(&self) -> bool {
        asked();
        true
    }

    fn owns_flights(&self) -> bool {
        asked();
        true
    }

    fn in_flight(&self, runtime: &Runtime, view: &dyn View) -> Py<Vec<Value>> {
        asked();
        runtime.native_flights(view)
    }

    fn route_allowed(&self, runtime: &Runtime, record: &Value, answer: &Said) -> bool {
        asked();
        runtime.native_route_allowed(record, answer)
    }

    fn refused_empty(&self) -> bool {
        asked();
        headless::EMPTY_REFUSED.load(Ordering::SeqCst)
    }

    fn clear_refusal(&self) {
        asked();
        headless::EMPTY_REFUSED.store(false, Ordering::SeqCst);
    }
}
