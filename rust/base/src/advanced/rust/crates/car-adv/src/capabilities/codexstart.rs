//! The code of `start_with_codex` (`control/codexstart.py`'s `StartWithCodex`): the route it names at P9, and what core
//! made of it. The create itself is `control::codexstart`'s. What core made of the route is `told` (car-policy's
//! `StartRoute::told`, which car-control's start for Codex calls), written to the journal as the capability's own code.

use std::sync::{Arc, Mutex, PoisonError};

use car_config::Paths;
use car_machine::json::{Str, Value};
use car_policy::plug::StartRoute;

use super::{Binding, Code, Raised, Said, Spoke};
use crate::control::codexstart::{Create, Runner};

#[derive(Default)]
struct Inner {
    binding: Option<Binding>,
    acted: Option<Box<dyn FnOnce() + Send>>,
}

/// `StartWithCodex(paths)`: the capability's code.
pub struct StartWithCodex {
    pub paths: Paths,
    inner: Arc<Mutex<Inner>>,
    create: Create,
}

/// The route core carries out at P9: this capability's object, as the reference hands back `self`.
pub struct Route {
    inner: Arc<Mutex<Inner>>,
    create: Create,
}

fn lock(inner: &Mutex<Inner>) -> std::sync::MutexGuard<'_, Inner> {
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Route {
    /// `start(command)`: the create for `command`, and the created pid or why it failed. Never raises.
    pub fn run(&self, command: &str) -> Value {
        self.create.run(command)
    }

    /// `told(word)`: what core made of the route, written to the journal as the capability's own code - `running`
    /// sampled by the day with no line; a word it has no code for is not written. Never raises.
    pub fn told(&self, said: &Value) {
        let acted = lock(&self.inner).acted.take();
        let Value::Str(text) = said else {
            return;
        };
        {
            let inner = lock(&self.inner);
            let Some(binding) = inner.binding.as_ref() else {
                return;
            };
            if text.as_str() == Some("running") {
                let _ = binding.with(|scoped| scoped.sample(said));
                return;
            }
        }
        if let Some(acted) = acted {
            acted();
        }
        let inner = lock(&self.inner);
        if let Some(binding) = inner.binding.as_ref() {
            let _ = binding.with(|scoped| scoped.count(said));
        }
    }
}

impl StartRoute for Route {
    fn start(&self, command: &[String]) -> Value {
        self.run(&command.join(" "))
    }

    /// Core's `_tell` (car-control `codexstart::tell`, Integration 12): the word core made of this route.
    fn told(&self, word: &str) {
        Route::told(self, &Value::Str(Str::new(word)));
    }
}

impl StartWithCodex {
    /// `StartWithCodex(paths)` with car-platform's PowerShell.
    pub fn new(paths: Paths) -> StartWithCodex {
        StartWithCodex::with(
            paths,
            Arc::new(|script, values, timeout| {
                car_platform::pwsh::run(
                    &car_platform::spawn::SystemStarter,
                    script,
                    values,
                    timeout,
                )
            }),
            Arc::new(|| car_platform::pwsh::executable().is_some()),
        )
    }

    /// The code with a runner of a test's own (no test starts a real process or reaches WMI).
    pub fn with(
        paths: Paths,
        runner: Runner,
        available: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> StartWithCodex {
        StartWithCodex {
            paths,
            inner: Arc::new(Mutex::new(Inner::default())),
            create: Create { runner, available },
        }
    }

    /// The route this code names (`self`).
    pub fn route(&self) -> Route {
        Route {
            inner: Arc::clone(&self.inner),
            create: self.create.clone(),
        }
    }
}

impl Code for StartWithCodex {
    fn start_route(&mut self, _request: &Value) -> Spoke {
        Ok(Said::StartRoute(Box::new(self.route())))
    }

    fn bind(&mut self, binding: Binding) -> Option<Result<(), Raised>> {
        lock(&self.inner).binding = Some(binding);
        Some(Ok(()))
    }

    fn acted_when_told(&mut self, told: Box<dyn FnOnce() + Send>) -> Option<Result<(), Raised>> {
        lock(&self.inner).acted = Some(told);
        Some(Ok(()))
    }

    fn as_any(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

/// `make(paths)`: the capability's code, as `registry.py` names it.
pub fn make(paths: &Paths) -> Option<Box<dyn Code>> {
    Some(Box::new(StartWithCodex::new(paths.clone())))
}
