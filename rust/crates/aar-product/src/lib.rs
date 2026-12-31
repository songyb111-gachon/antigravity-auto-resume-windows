//! Standard desktop composition. The quota is read when the engine asks for it.
#![forbid(unsafe_code)]

pub mod commands;
mod compat;
mod consent;
pub use consent::DesktopBackend;
#[cfg(test)]
mod fixture;
mod history;
mod maker;
mod parts;
mod relay;
mod spec;
mod watch;

use antigravity_cli::{Glance, Program, QuotaReader};
use antigravity_io::{
    clock::{Clock, SystemClock},
    data::Home,
    files::Fault,
    home,
    meter::{Gauge, Reading},
    reader::Desktop,
    relay::Folders,
};
use app_antigravity::relay::name::HomeKind;
use app_contract::{
    error::Read,
    evidence::{QuotaKey, Scope, Usage},
    ids::{RouteId, SurfaceId, Time},
    spec::Edition,
    traits::{Application, Meter},
};
use car_appjoin::{App, AppSource, Join, NotJoined, Parts};
use host_proc::{Snapshot, antigravity::desktop_starts};
use std::{path::Path, rc::Rc, sync::Arc};

pub use parts::Antigravity;
pub use spec::SPEC;

// Refuse a build of these parts with another product's settings and store.
const _: () = assert!(matches!(
    car_brand::names::THIS.id.as_bytes(),
    b"antigravity"
));

pub struct Standard {
    quota: Rc<QuotaReader<'static>>,
}

impl Standard {
    pub fn new(program: Arc<Program>) -> Self {
        Self {
            quota: Rc::new(QuotaReader::new(program, &SystemClock)),
        }
    }

    pub fn newest(&self) -> Glance {
        self.quota.newest()
    }

    /// The reading held now answers. One that is old or absent is read again on a thread of the reader's own, so a slow
    /// `agy` never holds the store or a last look; and with nothing waiting for a quota, nobody asks and nothing starts
    /// (`transport.usage`).
    pub fn parts(&self, desktop: &Path, product: &Path) -> Result<Parts, Fault> {
        let quota = self.quota.clone();
        desktop_parts(desktop, product, Arc::new(SystemClock), move |now| {
            Some(quota.read(None).fresh(now).0)
        })
    }
}

/// Keep the scan and the launch on the same memory of stops and quota pools.
pub fn joined(parts: Parts) -> Result<(AppSource, DesktopBackend), NotJoined> {
    let join = Join::new(parts)?;
    Ok((AppSource(join.clone()), DesktopBackend(join)))
}

struct Local {
    scope: Scope,
    home: Home,
    relay: Folders,
    clock: Arc<dyn Clock>,
    reading: Box<dyn Fn(Time) -> Option<Reading>>,
}

fn starts() -> Option<Vec<Option<u64>>> {
    Snapshot::take().as_ref().map(desktop_starts)
}

impl App for Local {
    fn with(&self, ask: &mut dyn FnMut(&Application<'_>)) {
        let desktop = Desktop::new(self.scope.clone(), self.home.clone(), self.clock.as_ref())
            .with_relay(self.relay.clone())
            .with_desktop_processes(&starts);
        let gauge = Asked {
            desktop: &desktop,
            local: self,
        };
        ask(&Application {
            reader: Some(&desktop),
            sender: Some(&desktop),
            meter: Some(&gauge),
            activity: Some(&desktop),
            pending: None,
        });
    }
}

/// A look at a conversation or at what runs asks nothing about the quota, so it takes no reading and starts none.
struct Asked<'a> {
    desktop: &'a Desktop<'a>,
    local: &'a Local,
}

impl Meter for Asked<'_> {
    fn usage(&self, scope: &Scope, quota: &QuotaKey) -> Read<Usage> {
        let reading = Time::new(self.local.clock.wall()).and_then(&self.local.reading);
        Gauge::new(self.desktop, reading).usage(scope, quota)
    }
}

/// Bind a single desktop home and a snapshot of usage. There is no CLI sender.
pub fn desktop_parts(
    desktop: &Path,
    product: &Path,
    clock: Arc<dyn Clock>,
    reading: impl Fn(Time) -> Option<Reading> + 'static,
) -> Result<Parts, Fault> {
    let home = Home::open(desktop)?;
    let key = home::key(HomeKind::Record, home.root())?;
    let scope = Scope {
        root: SPEC.identities.root(&key).ok_or(Fault::Refused)?,
        surface: SurfaceId::lit("desktop"),
    };
    let root = product.join(product_names::RELAY_DIR);
    let relay = Folders::open(&root)?;
    let hands = relay::Relay::new(root, &home, clock.clone())?;
    Ok(Parts {
        spec: &SPEC,
        scope: scope.clone(),
        edition: Edition::Standard,
        route: RouteId::lit("relay"),
        app: Box::new(Local {
            home,
            scope,
            relay,
            clock: clock.clone(),
            reading: Box::new(reading),
        }),
        hands: Box::new(hands),
        clock: Box::new(move || clock.wall()),
    })
}
