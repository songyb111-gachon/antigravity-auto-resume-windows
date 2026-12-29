//! Discover a desktop for compatibility, and separately prove a relay's own two parents.
use super::{
    Id, Snapshot, Status,
    trust::{Held, Trust, Verdict, same},
};
use antigravity_io::relay::{
    child::Launcher,
    worker::{Asked, Ground, Standing},
};
use app_antigravity::relay::worker::Evidence;
use std::path::{Path, PathBuf};

const GOOGLE: &str = "Google LLC";
const DESKTOP: &str = "Antigravity.exe";
const SERVER: &str = "language_server.exe";

#[derive(PartialEq, Eq, Debug)]
pub enum Installation {
    Running(PathBuf),
    Default(PathBuf),
    Ambiguous,
    Unknown,
}

/// Only a complete scan can promote the installer's location to the answer.
pub fn discover(snapshot: &Snapshot, trust: &Trust, local_appdata: &Path) -> Installation {
    let mut found: Option<PathBuf> = None;
    let mut unknown = false;
    for (i, row) in snapshot.0.values().filter(|row| row.desktop).enumerate() {
        if i >= 128 {
            return Installation::Unknown;
        }
        let Some(process) = super::win::Process::open(*row) else {
            unknown = true;
            continue;
        };
        let Some(path) = process.image().map(PathBuf::from) else {
            unknown = true;
            continue;
        };
        match trust.verify(&path, DESKTOP, GOOGLE) {
            Some(Some(held)) if held.predates(row.id) && process.live() => {
                if found.as_ref().is_some_and(|first| !same(first, &path)) {
                    return Installation::Ambiguous;
                }
                found = Some(path);
            }
            Some(None) => {}
            _ => unknown = true,
        }
    }
    if unknown {
        return Installation::Unknown;
    }
    if let Some(path) = found {
        return Installation::Running(path);
    }
    let path = local_appdata
        .join("Programs")
        .join("Antigravity")
        .join(DESKTOP);
    match trust.check(&path, DESKTOP, GOOGLE) {
        Verdict::Trusted => Installation::Default(path),
        _ => Installation::Unknown,
    }
}

/// Retain the image handles across both Ground checks and through the launch.
pub struct Binding {
    relay: Id,
    server: Id,
    desktop: Id,
    program: PathBuf,
    _app: Held,
    _server: Held,
}

impl Binding {
    /// The caller supplies the identity of the relay itself. No search for a different live pair.
    pub fn bind(snapshot: &Snapshot, relay: Id, trust: &Trust) -> Option<Self> {
        let server = snapshot.parent(relay)?;
        let desktop = snapshot.parent(server)?;
        let app = snapshot.details(desktop)?;
        let language = snapshot.details(server)?;
        let program = app
            .image
            .parent()?
            .join("resources")
            .join("bin")
            .join(SERVER);
        if !same(&program, &language.image) {
            return None;
        }
        let _app = trust.running(&app.image, DESKTOP, GOOGLE, desktop)?;
        let _server = trust.running(&language.image, SERVER, GOOGLE, server)?;
        let binding = Self {
            relay,
            server,
            desktop,
            program: language.image,
            _app,
            _server,
        };
        (binding.check(snapshot) == Some(true)).then_some(binding)
    }
    pub fn check(&self, snapshot: &Snapshot) -> Option<bool> {
        for id in [self.desktop, self.server, self.relay] {
            match snapshot.identity(id.pid) {
                Status::Gone => return Some(false),
                Status::Unknown => return None,
                Status::Found(now) if now != id => return Some(false),
                _ => {}
            }
        }
        Some(
            snapshot.parent(self.relay) == Some(self.server)
                && snapshot.parent(self.server) == Some(self.desktop),
        )
    }
    pub fn app_alive(&self) -> Option<bool> {
        self.check(&Snapshot::take()?)
    }
}

/// The remaining Ground methods belong to the store and plugin. Require the caller's
/// separate wrapper and server-address checks before offering the pinned executable.
pub struct RelayGround<'a> {
    pub binding: &'a Binding,
    pub other: &'a dyn Ground,
    pub agentapi_ready: &'a (dyn Fn() -> Option<bool> + Sync),
}

impl Ground for RelayGround<'_> {
    fn app_alive(&self) -> Option<bool> {
        self.binding.app_alive()
    }
    fn launcher(&self) -> Option<Launcher> {
        if !(self.agentapi_ready)()? || !self.app_alive()? {
            return None;
        }
        Launcher::new(self.binding.program.clone(), vec!["agentapi".into()])
    }
    fn standing(&self, asked: &Asked) -> Standing {
        self.other.standing(asked)
    }
    fn model_permitted(&self, asked: &Asked) -> Option<bool> {
        self.other.model_permitted(asked)
    }
    fn plugin_enabled(&self) -> Option<bool> {
        self.other.plugin_enabled()
    }
    fn under_lock(&self, asked: &Asked, go: &mut dyn FnMut(Evidence<'_>)) -> bool {
        self.other.under_lock(asked, go)
    }
}
