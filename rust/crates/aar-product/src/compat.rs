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
    fn view(&self, at: &Installed<'_>, state: &Path, _: &Map) -> Value {
        // Diagnostics exports this call directly, without a redaction pass.
        Desktop::read(self.app_here(), state, &self.home(), None, at.now).view(
            at.project_root,
            state,
            false,
        )
    }

    fn live(
        &self,
        at: &Installed<'_>,
        state: &Path,
        home: &str,
        _: &Value,
    ) -> Result<Value, Raised> {
        // This argument is a legacy codex_exe setting. Only the CLI can name agy.
        Ok(
            Desktop::read(self.app_here(), state, home, None, at.now).view(
                at.project_root,
                state,
                true,
            ),
        )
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
mod tests {
    use super::*;
    use crate::fixture::{Scratch, facts};
    use app_antigravity::relay::document::{Beat, Identity};

    fn setup(tag: &str) -> Scratch {
        let folder = Scratch::new(tag);
        let files = data(folder.0.to_str().unwrap());
        std::fs::create_dir_all(&files).unwrap();
        for (key, file) in [
            ("data", product_names::COMPAT_DATA),
            ("table", product_names::REPORTED),
        ] {
            std::fs::write(files.join(file), facts()[key].to_string()).unwrap();
        }
        folder
    }

    fn expected(key: &str) -> Value {
        car_machine::json::from_str(&facts()[key].to_string()).unwrap()
    }

    fn running(home: &Path) -> Desktop {
        Desktop {
            home: Some(home.to_owned()),
            relay: Some(RelayStatus::On(Beat {
                identity: Identity {
                    pid: 42,
                    started_at: 1760000000.0,
                },
                version: None,
                takes_model: false,
                takes_records: false,
                drop_folder: "requests",
            })),
            version: Some("2.3.4".into()),
            source: Executable::Running,
            unsure: false,
            agy: true,
        }
    }

    #[test]
    fn setup_needs_one_trusted_location() {
        let path = Path::new(r"D:\invented\Antigravity.exe");
        assert_eq!(
            location(&Installation::Running(path.into())),
            Some((path, Executable::Running))
        );
        assert_eq!(
            location(&Installation::Default(path.into())),
            Some((path, Executable::DefaultFolder))
        );
        assert_eq!(location(&Installation::Ambiguous), None);
        assert_eq!(location(&Installation::Unknown), None);
    }

    #[test]
    fn public_view() {
        let scratch = setup("view");
        let view = running(&scratch.0).view(scratch.0.to_str().unwrap(), &scratch.0, false);
        assert_eq!(view, expected("view"));
    }

    #[test]
    fn shown_in_the_status() {
        let scratch = setup("shown");
        let root = scratch.0.to_str().unwrap();
        let mut desktop = running(&scratch.0);
        desktop.agy = false;
        let mut shown = desktop.shown(root, &scratch.0).unwrap();
        assert_eq!(shown.shift_remove("relay_word"), Some("on".into()));
        assert_eq!(shown.shift_remove("quota_found"), Some(false.into()));
        // The published nine fields: no folder, no process, no counts of other people's reports.
        desktop.agy = true;
        let mut wanted = expected("summary").into_object().unwrap();
        assert_eq!(
            wanted.insert("agy_found".into(), false.into()),
            Some(true.into())
        );
        assert_eq!(shown, wanted);
        desktop.relay = Some(RelayStatus::Off);
        let shown = desktop.shown(root, &scratch.0).unwrap();
        assert_eq!(shown["relay"], "off".into());
        assert_eq!(shown["relay_word"], "no_answer".into());
    }

    #[test]
    fn a_report_names_the_version_and_what_was_checked() {
        let said = |version: Value, word: &str| {
            let view = object([("version", version), ("compatibility", word.into())]);
            let said = Antigravity::default().reported(&view)?;
            Some((said.version, said.checked))
        };
        for word in ["VERIFIED", "CHECKED", "COMPATIBLE"] {
            let wanted = Some(("2.3.4".to_owned(), vec!["engine_present"]));
            assert_eq!(said("2.3.4".into(), word), wanted);
        }
        for word in ["FAILED_HERE", "INCOMPATIBLE", "UNKNOWN", "verified", ""] {
            assert_eq!(
                said("2.3.4".into(), word),
                Some(("2.3.4".to_owned(), vec![]))
            );
        }
        assert_eq!(said(Value::Null, "VERIFIED"), None);
    }

    #[test]
    fn private_to_public() {
        let scratch = setup("private");
        let view = running(&scratch.0).view(scratch.0.to_str().unwrap(), &scratch.0, true);
        let Value::Object(fields) = &view else {
            panic!()
        };
        assert!(matches!(fields.get("identity"), Some(Value::Array(_))));
        assert!(matches!(fields.get("home"), Some(Value::Str(_))));
        let public = Antigravity::default()
            .compatibility()
            .unwrap()
            .summary(&view);
        assert_eq!(public, Some(expected("summary")));
    }

    #[test]
    fn import_and_refusal() {
        let scratch = setup("import");
        let at = Installed {
            project_root: scratch.0.to_str().unwrap(),
            version: "0".into(),
            now: 0.0,
        };
        let import = |file| {
            let path = data(at.project_root).join(file);
            Antigravity::default()
                .import(
                    &at,
                    &scratch.0,
                    &path.to_str().unwrap().into(),
                    &Value::Null,
                )
                .ok()
        };
        assert_eq!(
            import(product_names::COMPAT_DATA),
            Some(expected("imported"))
        );
        let old = std::fs::read(cache(&scratch.0)).unwrap();
        assert_eq!(import(product_names::REPORTED), Some(expected("refused")));
        assert_eq!(std::fs::read(cache(&scratch.0)).unwrap(), old);
    }

    #[test]
    fn named_cli_alone() {
        let scratch = Scratch::new("agy");
        let root = &scratch.0;
        let bin = root.join("agy/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let file = bin.join("agy.exe");
        std::fs::write(&file, b"fixture only").unwrap();
        assert!(found_cli(root, root, None, root, ""));
        assert!(found_cli(root, root, Some(&file), root, ""));
        assert!(!found_cli(
            root,
            root,
            Some(&root.join("absent.exe")),
            root,
            ""
        ));
    }

    #[test]
    fn no_downloader() {
        let answer = Antigravity::default().refresh("", Path::new("")).ok();
        assert_eq!(
            answer,
            Some(object([
                ("answer", "unavailable".into()),
                ("sequence", Value::Null),
                ("reason", Value::Null)
            ]))
        );
    }
}
