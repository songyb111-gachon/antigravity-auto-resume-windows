//! What `enable`, `stop`, `status` and `install` ask before they change or say anything (v0.6.29).

use super::*;

impl App {
    /// The state for a switch on, which an older watcher that still owns an older state refuses (E4).
    pub(super) fn open_to_enable(&self) -> Result<Opened, CliError> {
        let opened = self.open_state()?;
        if matches!(opened, Opened::Legacy(_)) && self.watcher_running() != Some(false) {
            return Err(CliError(car_store::open::UPGRADE_PENDING.to_owned()));
        }
        Ok(opened)
    }

    /// `--lookback-hours`, checked and not stored yet: it is every conversation's, so an `enable` that is refused leaves it.
    pub(super) fn lookback_asked(&self, args: &Namespace) -> Result<Option<Value>, CliError> {
        let crate::argparse::Got::Float(hours) = args.get("lookback_hours") else {
            return Ok(None);
        };
        let mut changes = Map::new();
        changes.insert(Str::from("detection_lookback_hours"), Value::Float(*hours));
        let changes = Value::Object(changes);
        car_policy::settings::validate_update(&*self.host().os(), &changes).map_err(refused)?;
        self.paths
            .ensure()
            .map_err(|raised| CliError(raised.message()))?;
        Ok(Some(changes))
    }

    /// The lookback stored, once nothing refuses the command any more.
    pub(super) fn store_lookback(&mut self, changes: Option<Value>) -> Result<(), CliError> {
        if let Some(changes) = changes {
            let os = self.host().os();
            let file = self.paths.path(Which::SettingsFile);
            self.settings = car_policy::settings::update(&*os, file, &changes).map_err(refused)?;
        }
        Ok(())
    }

    /// Whether recovery is on: the stored switch, unless an administrator's policy holds it off.
    pub(super) fn recovery_on(&self, stored: bool) -> bool {
        stored && !self.host().managed().disable_auto_resume
    }
}

fn refused(error: car_policy::settings::SettingsError) -> CliError {
    CliError(String::from_utf8_lossy(error.message().as_bytes()).into_owned())
}

/// What is said of a watcher that no stop reached and that is not known to be gone.
pub(super) fn not_stopped(running: Option<bool>) -> &'static str {
    match running {
        Some(true) => "a watcher is still running",
        _ => "watcher state could not be verified",
    }
}

pub(super) fn install_startup(app: &super::App) -> Result<(String, bool), super::CliError> {
    if let Some(current) = app
        .host()
        .startup_read()
        .map_err(|raised| CliError(raised.message))?
        && !current.is_empty()
        && !car_platform::startup::run_belongs_to(&current, &app.paths.home)
    {
        return Err(CliError("Cannot write the current user's Run key".into()));
    }
    let command = watcher_command(&app.paths.home);
    let changed = app
        .host()
        .startup_install(&command)
        .map_err(|raised| CliError(raised.message))?;
    Ok((command, changed))
}
