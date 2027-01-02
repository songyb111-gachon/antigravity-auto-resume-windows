//! Reading for Checkup and Rescan cannot create a relay directory or acquire
//! a sending backend. The watcher gets its own, separately bound join.
use crate::{
    Antigravity, SPEC, compat, history::History, maker::Maker, rescan::DesktopJudge, rules::RULES,
};
use antigravity_io::{
    clock::SystemClock,
    data::Home,
    home,
    reader::{Desktop, Notes},
};
use app_antigravity::relay::name::HomeKind;
use app_contract::{
    error::Answer,
    evidence::{Check, Scope},
    ids::{RouteId, SurfaceId, Time},
    spec::Edition,
    traits::{Application, Undo},
};
use car_appjoin::{
    App, AppSource, Filled, Join, Parts, Rules,
    hands::{Did, Hands},
};
use car_control::{
    Control,
    host::{Host, Judge, Raised},
};
use car_watcher::{
    app::EngineMaker,
    clock::wall,
    fail::Res,
    parts::{AppParts, CommandLine, EngineSource, HomeReader, not_offered},
};
use std::{path::Path, sync::Arc, time::Duration};

struct ReadOnly(Home, Scope, Notes);

impl App for ReadOnly {
    fn rules(&self) -> Rules {
        RULES
    }

    fn step_identity(&self, seen: &Check) -> Answer<Time> {
        self.2.began(seen)
    }

    fn with(&self, ask: &mut dyn FnMut(&Application<'_>)) {
        let desktop = Desktop::new(self.1.clone(), self.0.clone(), &SystemClock)
            .with_notes(&self.2)
            .only_looking();
        ask(&Application {
            reader: Some(&desktop),
            sender: None,
            meter: None,
            activity: Some(&desktop),
            pending: None,
        });
    }
}

struct NoSend;
impl Hands for NoSend {
    fn act(&self, _: &Filled) -> Did {
        Did::Untouched("read_only")
    }
    fn undo(&self, _: &Undo, _: Duration) {}
}

fn reader(host: &Arc<dyn Host>, home: &str) -> Res<History> {
    if host.parts().app() != car_brand::names::THIS.id || !Path::new(home).is_absolute() {
        return Err(not_offered("Antigravity history"));
    }
    Ok(History(home.to_owned()))
}

impl AppParts for Antigravity {
    // runtime/loop.py asks whether this installation's relay is on. A running
    // Desktop alone cannot show that the plugin is reading this history.
    fn history_expected(&self) -> Option<Option<bool>> {
        let state = self.watcher_state.lock().ok().and_then(|path| path.clone());
        Some(
            state
                .and_then(|state| compat::relay(&state, wall()))
                .map(|beat| beat.identity().is_some()),
        )
    }

    fn maker(&self) -> Box<dyn EngineMaker> {
        Box::new(Maker::new(self))
    }

    /// A folder that cannot be read is said to be so, never that nothing was found in it (`checkup._from`).
    fn partial_checkup(&self) -> bool {
        true
    }

    fn rescan_judge(&self, control: &Control, now: f64) -> Option<Result<Box<dyn Judge>, Raised>> {
        let host = control.host.clone();
        let desktop = host.codex_home();
        Some(Ok(Box::new(DesktopJudge::new(host, &desktop, now))))
    }

    fn home_reader(&self, host: &Arc<dyn Host>, _: &str, home: &str) -> Res<Box<dyn HomeReader>> {
        let reader = reader(host, home)?;
        if let Some(note) = &self.report {
            return Ok(Box::new(crate::history::Observed(reader, note.clone())));
        }
        Ok(Box::new(reader))
    }

    fn source(&self, host: &Arc<dyn Host>, _: &str, home: &str) -> Res<Box<dyn EngineSource>> {
        let missing = || not_offered("Antigravity history");
        let reader = reader(host, home)?;
        let folder = Home::inspection(Path::new(&reader.0)).map_err(|_| missing())?;
        let key = home::key(HomeKind::Record, folder.root()).map_err(|_| missing())?;
        let scope = Scope {
            root: SPEC.identities.root(&key).ok_or_else(missing)?,
            surface: SurfaceId::lit("desktop"),
        };
        let join = Join::new(Parts {
            spec: &SPEC,
            scope: scope.clone(),
            edition: Edition::Standard,
            route: RouteId::lit("relay"),
            app: Box::new(ReadOnly(folder, scope, Notes::default())),
            hands: Box::new(NoSend),
            clock: Box::new(wall),
        })
        .map_err(|_| missing())?;
        Ok(Box::new(AppSource(join)))
    }

    fn commands(&self) -> Option<&dyn CommandLine> {
        Some(self)
    }

    fn setup_finds_app(&self) -> bool {
        compat::discover()
            .as_ref()
            .and_then(compat::installed)
            .is_some()
    }
}
