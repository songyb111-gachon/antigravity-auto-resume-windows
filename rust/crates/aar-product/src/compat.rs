//! The window and the command line ask for the same desktop facts. Only a
//! private, local answer can include the home and the heartbeat identity.
use crate::{Antigravity, commands, parts::running, starts};
use antigravity_cli::Program;
use antigravity_io::{
    compat::{self, Reports},
    data::Home,
    relay::status_in,
};
use app_antigravity::{
    readiness::compat::{Executable, Verdict},
    relay::document::RelayStatus,
};
use car_control::{
    host::Raised,
    parts::{Compatibility, Installed, Parts, Reported},
};
use car_machine::{
    json::{Map, Str, Value},
    pyval,
};
use host_proc::{
    Snapshot,
    antigravity::{Choice, Installation, discover_held},
    trust::Trust,
};
use std::{
    env,
    path::{Path, PathBuf},
    sync::LazyLock,
};

mod rows;

pub(crate) fn object<const N: usize>(items: [(&str, Value); N]) -> Value {
    Value::Object(
        items
            .into_iter()
            .map(|(key, value)| (Str::from(key), value))
            .collect(),
    )
}

pub(crate) fn data(root: &str) -> PathBuf {
    Path::new(root)
        .join("src")
        .join(product_names::PACKAGE)
        .join("data")
}

pub(crate) fn cache(state: &Path) -> PathBuf {
    state.join("desktop-compat.json")
}

pub(crate) fn discover() -> Option<Choice> {
    // A simulated inventory cannot prove the identity of a running desktop.
    if cfg!(debug_assertions) && car_platform::realworld::stand_in_processes().is_some() {
        return None;
    }
    let local = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    if !local.is_absolute() {
        return None;
    }
    // Windows' signature check reads the whole program, and the gate asks at every tick. The answer is kept by the file
    // itself, so one that was replaced is checked again.
    static TRUST: LazyLock<Trust> = LazyLock::new(Trust::default);
    Some(discover_held(&Snapshot::take()?, &TRUST, &local))
}

pub(crate) fn installed(choice: &Choice) -> Option<(&Path, Executable)> {
    location(choice.installation())
}

fn location(found: &Installation) -> Option<(&Path, Executable)> {
    match found {
        Installation::Running(path) => Some((path, Executable::Running)),
        Installation::Default(path) => Some((path, Executable::DefaultFolder)),
        _ => None,
    }
}

pub(crate) fn relay(state: &Path, now: f64) -> Option<RelayStatus> {
    let root = state.parent()?.join(product_names::RELAY_DIR);
    Some(status_in(&root, || now))
}

// Use the quota reader's own path search. This asks only whether it
// found a plain file. No executable obtained here is kept for a launch.
fn found_cli(state: &Path, profile: &Path, named: Option<&Path>, local: &Path, path: &str) -> bool {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let seen = Arc::new(AtomicBool::new(false));
    let note = seen.clone();
    let observe = move |_: &Path, _: &std::fs::File| {
        note.store(true, Ordering::Relaxed);
        false
    };
    match named {
        Some(file) => Program::named(file, profile, state, observe),
        None => Program::locate(local, path, profile, state, observe),
    };
    seen.load(Ordering::Relaxed)
}

fn located(state: &Path, named: Option<&str>) -> bool {
    let Some(profile) = env::var_os("USERPROFILE").map(PathBuf::from) else {
        return false;
    };
    let configured = env::var_os(product_names::ENV_CODEX_EXE).filter(|v| !v.is_empty());
    let named = named
        .filter(|name| !name.is_empty())
        .map(Path::new)
        .or_else(|| configured.as_deref().map(Path::new));
    let local = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default());
    let path = env::var("PATH").unwrap_or_default();
    found_cli(state, &profile, named, &local, &path)
}

pub(crate) struct Desktop {
    pub home: Option<PathBuf>,
    pub relay: Option<RelayStatus>,
    pub version: Option<String>,
    pub source: Executable,
    /// An Antigravity runs that nobody could check, or two different ones, or the process list could not be read.
    pub unsure: bool,
    pub agy: bool,
}

impl Desktop {
    /// Whether Antigravity runs, as far as it is known.
    pub fn runs(&self) -> Option<bool> {
        (!self.unsure).then_some(self.source == Executable::Running)
    }

    /// `choice` is what [`discover`] found, or what [`Antigravity::app_here`] did.
    pub fn read(
        choice: Option<Choice>,
        state: &Path,
        home: &str,
        named: Option<&str>,
        now: f64,
    ) -> Self {
        let source = choice
            .as_ref()
            .and_then(installed)
            .map_or(Executable::NotFound, |(_, v)| v);
        Self {
            home: Home::open(Path::new(home))
                .ok()
                .map(|folder| folder.root().to_owned()),
            relay: relay(state, now),
            version: choice.and_then(|found| found.file_version()),
            unsure: source != Executable::Running && running(starts().as_deref()) != Some(false),
            source,
            agy: located(state, named),
        }
    }

    /// What every reader may see of it in the status (the published `_status` of the tool server), with the two words
    /// the shared window and the checkup look for: the relay as a person can act on it, and whether `agy` is there.
    /// What others reported stays with the compatibility view.
    pub fn shown(&self, root: &str, state: &Path) -> Option<Map> {
        let view = self.view(root, state, false);
        let mut shown = summary(&view)?;
        shown.insert("relay_word".into(), commands::relay(self).into());
        shown.insert("quota_found".into(), self.agy.into());
        Some(shown)
    }

    pub fn view(&self, root: &str, state: &Path, private: bool) -> Value {
        let files = data(root);
        let selected = compat::desktop_data(&files.join(product_names::COMPAT_DATA), &cache(state));
        let version = self.version.as_deref();
        let (standing, counts) =
            Reports::default().lookup(&files.join(product_names::REPORTED), version);
        let source = match self.source {
            Executable::Running => "running",
            Executable::DefaultFolder => "default_folder",
            Executable::NotFound => "none",
        };
        let identity = self.relay.as_ref().and_then(RelayStatus::identity);
        let mut out = object([
            ("home_found", self.home.is_some().into()),
            (
                "relay",
                self.relay
                    .as_ref()
                    .map_or("unknown", RelayStatus::as_str)
                    .into(),
            ),
            ("relay_reachable", identity.is_some().into()),
            ("app", version.map_or(Value::Null, |_| "Antigravity".into())),
            ("version", version.map_or(Value::Null, Value::from)),
            ("version_source", source.into()),
            ("agy_found", self.agy.into()),
            ("compatibility", selected.verdict(version).as_str().into()),
            (
                "compatibility_data",
                object([
                    ("source", selected.source.as_str().into()),
                    (
                        "sequence",
                        selected.sequence().map_or(Value::Null, Value::from),
                    ),
                ]),
            ),
            (
                "reported",
                object([
                    ("state", standing.as_str().into()),
                    ("reports", counts.reports.into()),
                    ("worked", counts.worked.into()),
                    ("failed", counts.failed.into()),
                    ("neither", counts.neither.into()),
                    ("both", counts.both.into()),
                ]),
            ),
        ]);
        if private && let Value::Object(map) = &mut out {
            let home = self.home.as_deref().and_then(Path::to_str);
            map.insert("home".into(), home.map_or(Value::Null, Value::from));
            map.insert(
                "identity".into(),
                identity.map_or(Value::Null, |id| {
                    Value::Array(vec![id.pid.into(), id.started_at.into()])
                }),
            );
        }
        out
    }
}

impl Compatibility for Antigravity {
    fn view(&self, at: &Installed<'_>, state: &Path, settings: &Map) -> Value {
        // Diagnostics exports this call directly. Build the rows from the public view only.
        let desktop = Desktop::read(self.app_here(), state, &self.home(), None, at.now);
        let locale = car_words::l10n::resolve(
            settings.get("interface_language").and_then(pyval::text),
            &|name| env::var(name).ok(),
            &car_platform::languages::preferred_ui_languages,
        );
        let view = desktop.view(at.project_root, state, false);
        rows::card(view, commands::relay(&desktop), locale)
    }

    fn live(
        &self,
        at: &Installed<'_>,
        state: &Path,
        home: &str,
        _: &Value,
    ) -> Result<Value, Raised> {
        // This argument is a legacy codex_exe setting. Only the CLI can name agy.
        let desktop = Desktop::read(
            self.app_here(),
            state,
            home,
            self.command_program.as_deref().and_then(Path::to_str),
            at.now,
        );
        let locale = car_words::l10n::current(
            &|name| env::var(name).ok(),
            &car_platform::languages::preferred_ui_languages,
        );
        let view = desktop.view(at.project_root, state, true);
        Ok(rows::card(view, commands::relay(&desktop), locale))
    }

    fn import(
        &self,
        at: &Installed<'_>,
        state: &Path,
        target: &Str,
        _: &Value,
    ) -> Result<Value, Raised> {
        let result = compat::import_desktop_data(
            &data(at.project_root).join(product_names::COMPAT_DATA),
            &cache(state),
            Path::new(target.as_str().unwrap_or_default()),
        );
        Ok(object([
            ("imported", result.imported().into()),
            (
                "reason",
                result.reason.map_or(Value::Null, |why| why.as_str().into()),
            ),
            ("sequence", result.sequence.map_or(Value::Null, Value::from)),
        ]))
    }

    fn refresh(&self, _: &str, _: &Path) -> Result<Value, Raised> {
        // The core runs a Codex bootstrap and offers no downloaded bytes.
        Ok(object([
            ("answer", "unavailable".into()),
            ("sequence", Value::Null),
            ("reason", Value::Null),
        ]))
    }

    /// The Desktop's own file version, and what the compatibility word speaks for: the app being there, nothing of the
    /// relay or of a conversation (`ownreport/reading.py` `current_engine`).
    fn reported(&self, view: &Value) -> Option<Reported> {
        let said = |key| pyval::get(view, key).ok().and_then(pyval::text);
        let passed = said("compatibility")
            .and_then(Verdict::named)
            .is_some_and(Verdict::passes);
        Some(Reported {
            version: said("version")?.to_owned(),
            checked: passed.then_some("engine_present").into_iter().collect(),
        })
    }

    fn summary(&self, view: &Value) -> Option<Value> {
        summary(view).map(Value::Object)
    }
}

/// The fields every reader may see. None where the view is not one of ours.
fn summary(view: &Value) -> Option<Map> {
    let Value::Object(map) = view else {
        return None;
    };
    let mut out = Map::new();
    for key in [
        "home_found",
        "relay",
        "relay_reachable",
        "app",
        "version",
        "agy_found",
        "version_source",
        "compatibility",
    ] {
        out.insert(key.into(), map.get(key)?.clone());
    }
    let Value::Object(details) = map.get("compatibility_data")? else {
        return None;
    };
    out.insert(
        "compatibility_data".into(),
        object([
            ("source", details.get("source")?.clone()),
            ("sequence", details.get("sequence")?.clone()),
        ]),
    );
    Some(out)
}

#[cfg(test)]
mod tests;
