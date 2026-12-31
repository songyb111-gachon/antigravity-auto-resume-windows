//! Which Codex server the ChatGPT app runs: the pairing's steps, asked of the app through its own command.

use super::*;

/// What `_app_paired(app, backend)` answers (`commands/status.py`): the app's identity as the pairing found it (None
/// where none), the backend whose look that was, and that backend's `app_look` ("matched", "unmatched", "closed", or
/// None where the look was never taken).
#[derive(Clone, Debug, PartialEq)]
pub struct Pairing {
    pub identity: Option<Value>,
    pub looked: Found,
    pub app_look: Option<&'static str>,
}

/// The three things `_app_paired` asks, each stood in for by a test.
pub trait PairingSteps {
    /// `backend.app_identity()` of the backend kept now: (identity, the backend, its `app_look`).
    fn identity(&mut self) -> (Option<Value>, Found, Option<&'static str>);
    /// `app.engine_moved()`.
    fn moved(&mut self) -> bool;
    /// `app.backend()` again: Err where it raised ConfigError or AdapterError.
    fn again(&mut self) -> Result<(), Refusal>;
}

/// `_app_paired(app, backend)` (v0.6.24 final): the pairing of the backend found; where the app runs no server of it
/// and the engine moved (the file replaced, or the app serving from another official engine), the same look again on
/// the engine discovery finds now.
pub fn pairing_of(steps: &mut dyn PairingSteps) -> Pairing {
    let (identity, looked, app_look) = steps.identity();
    let identity = identity.filter(car_machine::pyval::truthy);
    if identity.is_some() || !steps.moved() {
        return Pairing {
            identity,
            looked,
            app_look,
        };
    }
    if steps.again().is_err() {
        return Pairing {
            identity: None,
            looked,
            app_look,
        };
    }
    let (identity, looked, app_look) = steps.identity();
    Pairing {
        identity: identity.filter(car_machine::pyval::truthy),
        looked,
        app_look,
    }
}

/// A command's App as `_app_paired` asks it: the backend [`backend`] kept, and discovery again.
struct CommandApp<'a> {
    project_root: &'a str,
    state_dir: &'a Path,
    codex_exe: Option<&'a str>,
    codex_home: &'a str,
    plug: &'a car_policy::plug::Guarded,
    /// The backend asked first (`backend`), answered where none is kept.
    given: Found,
    /// `bool(self._elsewhere_seen)`: a fresh App has seen none until `engine_moved` sees one.
    elsewhere_seen: bool,
    logged: Vec<String>,
}

impl CommandApp<'_> {
    /// The named engine, never second-guessed: the override or `CODEX_AUTO_RESUME_CODEX_EXE`.
    fn named(&self) -> bool {
        crate::enginemoved::named(self.codex_exe, &|name| std::env::var(name).ok())
    }

    /// `_served_elsewhere()`: the official engines the app main ran instead, each with its file's stamp.
    fn served_elsewhere(
        &self,
        backend: &Codex,
    ) -> std::collections::BTreeSet<(String, (u64, u128))> {
        let mut served = backend.served_elsewhere.clone();
        if served.is_empty() {
            served = self.plug.served_elsewhere();
        }
        crate::enginemoved::served_elsewhere(
            backend.system.as_ref(),
            served,
            self.named(),
            &file_stamp,
        )
    }
}

impl PairingSteps for CommandApp<'_> {
    fn identity(&mut self) -> (Option<Value>, Found, Option<&'static str>) {
        let mut held = kept();
        let Some((backend, _)) = held.as_mut() else {
            return (None, self.given.clone(), None);
        };
        // `app_identity` answers None for what it catches; anything else it raised ends the reference's command, and
        // reads here as no identity.
        let identity = backend.app_identity().ok().flatten();
        let looked = Found {
            codex_exe: backend.codex_exe.clone(),
            engine_version: backend
                .engine_version
                .clone()
                .unwrap_or_else(|| "None".to_owned()),
        };
        (identity, looked, backend.app_look)
    }

    fn moved(&mut self) -> bool {
        let mut held = kept();
        let line = {
            let Some((backend, stamp)) = held.as_ref() else {
                return false;
            };
            let moved = crate::enginemoved::moved(file_stamp(&backend.codex_exe), *stamp, || {
                !self.served_elsewhere(backend).is_empty()
            });
            match moved {
                None => return false,
                Some(moved) => {
                    // A fresh App has seen nothing yet, so any change is new: at once.
                    if moved == crate::enginemoved::Moved::Elsewhere {
                        self.elsewhere_seen = true;
                    }
                    moved.line()
                }
            }
        };
        self.logged.push(line.to_owned());
        *held = None;
        true
    }

    fn again(&mut self) -> Result<(), Refusal> {
        let mut logged = Vec::new();
        let found = discover(
            self.project_root,
            self.state_dir,
            self.codex_exe,
            self.codex_home,
            self.plug,
            self.elsewhere_seen,
            &mut logged,
        );
        self.logged.extend(logged);
        found.map(|_| ())
    }
}

/// `_app_paired(app, backend)` of the App a command builds, over the backend [`backend`] kept: the pairing, with the
/// lines the App logged meanwhile (`engine_moved`'s, and a second `App.backend()`'s), in order.
pub fn app_paired(
    project_root: &str,
    state_dir: &Path,
    codex_exe: Option<&str>,
    codex_home: &str,
    plug: &car_policy::plug::Guarded,
    backend: &Found,
) -> (Pairing, Vec<String>) {
    let mut app = CommandApp {
        project_root,
        state_dir,
        codex_exe,
        codex_home,
        plug,
        given: backend.clone(),
        elsewhere_seen: false,
        logged: Vec::new(),
    };
    let pairing = pairing_of(&mut app);
    (pairing, app.logged)
}

/// `codex.pairing.app_running_now()`: whether any process of the Codex app's package runs now; None where the process
/// list could not be read. This PC's real app is left out where the real-engine guard is on (car-codex `Platform`).
pub fn app_running_now() -> Option<bool> {
    car_codex::pairing::app_running_now(&car_codex::system::Platform::new())
}
