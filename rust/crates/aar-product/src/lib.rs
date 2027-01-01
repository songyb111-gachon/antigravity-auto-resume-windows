//! Standard desktop composition. The quota is read when the engine asks for it.
#![forbid(unsafe_code)]

pub mod commands;
mod compat;
mod consent;
pub use consent::DesktopBackend;
#[cfg(test)]
mod fixture;
mod heartbeat;
mod history;
mod maker;
mod parts;
mod quota;
mod relay;
pub mod rescan;
mod rules;
mod spec;
mod watch;

use antigravity_cli::Glance;
use antigravity_io::{
    clock::{Clock, SystemClock},
    data::{Home, kept::Kept},
    files::Fault,
    home,
    meter::{Gauge, Reading},
    reader::{Desktop, Notes},
    relay::Folders,
};
use app_antigravity::relay::name::HomeKind;
use app_contract::{
    error::{Answer, Read},
    evidence::{Check, QuotaKey, Scope, Usage},
    ids::{RouteId, SurfaceId, Time},
    spec::Edition,
    traits::{Application, Meter},
};
use car_appjoin::{App, AppSource, Join, NotJoined, Parts, Rules};
use host_proc::{Snapshot, antigravity::desktop_starts};
use std::{path::Path, rc::Rc, sync::Arc};

pub use parts::{Antigravity, BoundFinder, valid_desktop_home};
pub use quota::Finder;
pub use spec::SPEC;

// Refuse a build of these parts with another product's settings and store.
const _: () = assert!(matches!(
    car_brand::names::THIS.id.as_bytes(),
    b"antigravity"
));

pub struct Standard {
    quota: Rc<quota::Quota>,
}

impl Standard {
    /// `find` gives the approved quota program where one is installed.
    pub fn new(find: quota::Finder) -> Self {
        Self {
            quota: Rc::new(quota::Quota::new(find)),
        }
    }

    /// `None` while there is no `agy` to ask.
    pub fn newest(&self) -> Option<Glance> {
        self.quota.newest()
    }

    /// The reading held now answers. One that is old or absent is read again on a thread of the reader's own, so a slow
    /// `agy` never holds the store or a last look; and with nothing waiting for a quota, nobody asks and nothing starts
    /// (`transport.usage`).
    pub fn parts(&self, desktop: &Path, product: &Path) -> Result<Parts, Fault> {
        self.parts_with(desktop, product, relay::Last::default())
    }

    fn parts_with(
        &self,
        desktop: &Path,
        product: &Path,
        last: relay::Last,
    ) -> Result<Parts, Fault> {
        let quota = self.quota.clone();
        let reading = move |now, since| Some(quota.read(now, since));
        bind(desktop, product, Arc::new(SystemClock), reading, last)
    }
}

/// Keep the scan and the launch on the same memory of stops and quota pools.
pub fn joined(parts: Parts) -> Result<(AppSource, DesktopBackend), NotJoined> {
    let join = Join::new(parts)?;
    Ok((AppSource(join.clone()), DesktopBackend(join)))
}

/// What `agy` said last, asked for at the first time and, where the second is given, no older than that.
type Held = Box<dyn Fn(Time, Option<Time>) -> Option<Reading>>;

struct Local {
    scope: Scope,
    home: Home,
    relay: Folders,
    clock: Arc<dyn Clock>,
    reading: Held,
    notes: Notes,
    errors: rules::FirstAsked,
    limits: Kept,
    starts: Starts,
}

/// When each process of the app began, in Windows' own count; `None` where that cannot be read.
type Starts = fn() -> Option<Vec<Option<u64>>>;
fn starts() -> Option<Vec<Option<u64>>> {
    if cfg!(debug_assertions)
        && let Some(rows) = car_platform::realworld::stand_in_processes()
    {
        return rows.is_empty().then(Vec::new);
    }
    Snapshot::take().as_ref().map(desktop_starts)
}

impl App for Local {
    fn rules(&self) -> Rules {
        rules::RULES
    }

    fn step_identity(&self, seen: &Check) -> Answer<Time> {
        self.notes.began(seen)
    }

    /// A request, its claim and its answer are named by 128 random bits made for that request alone (`Desktop::prepare`),
    /// and our own hands take back exactly the file they wrote.
    fn safe_relay_cleanup(&self) -> bool {
        true
    }

    fn with(&self, ask: &mut dyn FnMut(&Application<'_>)) {
        let desktop = Desktop::new(self.scope.clone(), self.home.clone(), self.clock.as_ref())
            .with_notes(&self.notes)
            .with_relay(self.relay.clone())
            .with_desktop_processes(&self.starts);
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
        let local = self.local;
        let Some(now) = Time::new(local.clock.wall()) else {
            return Gauge::new(self.desktop, None).usage(scope, quota);
        };
        let last = local.notes.last();
        let stop = last.as_ref().and_then(|note| note.stop.clone());
        let since = local.errors.since(last, now);
        let reading = (local.reading)(now, since);
        let gauge = Gauge::new(self.desktop, reading).with_kept(&local.limits);
        let mut usage = gauge.usage(scope, quota)?;
        rules::unread(&mut usage, stop.as_ref(), now);
        Ok(usage)
    }
}

/// Bind a single desktop home, a snapshot of usage and of the app's processes. There is no CLI sender.
pub fn desktop_parts(
    desktop: &Path,
    product: &Path,
    clock: Arc<dyn Clock>,
    starts: Starts,
    reading: impl Fn(Time, Option<Time>) -> Option<Reading> + 'static,
) -> Result<Parts, Fault> {
    let last = relay::Last::default();
    bound(desktop, product, clock, starts, reading, last)
}

fn bind(
    desktop: &Path,
    product: &Path,
    clock: Arc<dyn Clock>,
    reading: impl Fn(Time, Option<Time>) -> Option<Reading> + 'static,
    last: relay::Last,
) -> Result<Parts, Fault> {
    bound(desktop, product, clock, starts, reading, last)
}

fn bound(
    desktop: &Path,
    product: &Path,
    clock: Arc<dyn Clock>,
    starts: Starts,
    reading: impl Fn(Time, Option<Time>) -> Option<Reading> + 'static,
    last: relay::Last,
) -> Result<Parts, Fault> {
    let home = Home::open(desktop)?;
    let key = home::key(HomeKind::Record, home.root())?;
    let scope = Scope {
        root: SPEC.identities.root(&key).ok_or(Fault::Refused)?,
        surface: SurfaceId::lit("desktop"),
    };
    let root = product.join(product_names::RELAY_DIR);
    let relay = Folders::open(&root)?;
    let hands = relay::Relay::new(root, &home, clock.clone(), last)?;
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
            notes: Notes::default(),
            errors: rules::FirstAsked::default(),
            limits: Kept::default(),
            starts,
        }),
        hands: Box::new(hands),
        clock: Box::new(move || clock.wall()),
    })
}
