//! Composition for a product with its own application boundary. Declarations alone never
//! install code. Select once, before reading saved state, and keep that selection for this plug.
use std::path::Path;

use car_machine::app::{
    error::{Answer, Reason},
    evidence::{QuotaKey, Scope},
    ids::ProductId,
    spec::{self, Ability, Edition, FeatureSpec, Spec},
    traits::Application,
};
use car_policy::plug::{Guarded, Point};

use super::*;
use crate::capabilities::Code;
use crate::plug::{AdvancedPlug, PLUG_API};
use crate::registry::{CapabilityDef, Registry, RegistryError};
use crate::runtime::Options;
use crate::seam::Edges;
use crate::statement::Catalogs;

type Make = dyn Fn(&Paths) -> Box<dyn Code> + Send + Sync;

/// A definition never travels without the code it describes. Capturing the app here
/// lets a code read its own live parts without a process-wide installation.
pub struct Capability {
    pub definition: CapabilityDef,
    pub make: Arc<Make>,
}

/// The implementation of a feature is optional even when its standard parts are present.
/// The product supplies its own statement catalogs and compatibility evidence.
pub trait Product: Send + Sync + 'static {
    fn spec(&self) -> &Spec;
    fn application(&self) -> Application<'_>;
    fn capability(self: Arc<Self>, feature: &FeatureSpec) -> Option<Capability>;
    /// A feature with required evidence remains absent until this installation proves it.
    fn proved(&self, _feature: &FeatureSpec) -> Answer<bool> {
        Answer::Unknown(Reason::NOT_LOOKED_AT)
    }
    fn catalogs(&self) -> Catalogs;
    fn edges(&self, _paths: &Paths) -> Box<dyn Edges + Send + Sync> {
        Box::new(super::unavailable::NoEvidence)
    }

    fn policy(&self) -> Result<crate::policy::Policy, crate::seam::Unavailable> {
        Ok(crate::product::system_policy())
    }

    /// An opt-in display of a reading the product has available for the status and tray.
    /// The product decides when to refresh its meter, and may omit this card.
    fn displayed_quota(&self) -> Option<(Scope, QuotaKey)> {
        None
    }

    /// The one scope whose conversations this dashboard may show.
    fn conversations(&self) -> Option<Scope> {
        None
    }
}

struct Table {
    app: Arc<dyn Product>,
    registry: Arc<Registry>,
    entries: Vec<Capability>,
}

fn available(app: Application<'_>, need: &Ability) -> bool {
    match need {
        Ability::Read => app.reader.is_some(),
        Ability::Send => app.sender.is_some(),
        Ability::Meter => app.meter.is_some(),
        Ability::Activity => app.activity.is_some(),
        Ability::Pending => app.pending.is_some(),
    }
}

impl Table {
    fn select(app: Arc<dyn Product>) -> Result<Self, RegistryError> {
        let spec = app.spec();
        if spec.product.id != ProductId::THIS || !spec::validate(spec).is_empty() {
            return Err(RegistryError(
                "invalid application table for this product".into(),
            ));
        }
        let application = app.application();
        let mut entries = Vec::new();
        for feature in spec.features {
            if feature.edition != Edition::Advanced
                || !feature
                    .needs
                    .iter()
                    .all(|need| available(application, need))
            {
                continue;
            }
            if !feature.evidence.is_empty() && !matches!(app.proved(feature), Answer::Known(true)) {
                continue;
            }
            let Some(entry) = app.clone().capability(feature) else {
                continue;
            };
            let definition = &entry.definition;
            if definition.id != feature.id.as_str() {
                return Err(RegistryError("wrong implementation for feature".into()));
            }
            // The native resubmission, queue and alternate delivery protocols cannot be
            // inferred from a generic Sender. No new path may take over an uncertain send.
            if definition.resends
                || definition.id == "once_more_when_unsure"
                || definition.points.contains(&Point::Unloaded)
                || definition.points.contains(&Point::Records)
            {
                continue;
            }
            let sends = definition.sends == Some(true)
                || definition
                    .points
                    .iter()
                    .any(|point| crate::registry::sending(*point).is_some());
            if sends
                && ![Ability::Read, Ability::Send, Ability::Meter]
                    .iter()
                    .all(|need| feature.needs.contains(need))
            {
                continue;
            }
            entries.push(entry);
        }
        loop {
            let before = entries.len();
            let have: BTreeSet<_> = entries
                .iter()
                .map(|entry| entry.definition.id.clone())
                .collect();
            entries.retain(|entry| entry.definition.requires.iter().all(|id| have.contains(id)));
            if entries.len() == before {
                break;
            }
        }
        let definitions = entries
            .iter()
            .map(|entry| entry.definition.clone())
            .collect();
        let registry = Arc::new(Registry::new(definitions)?);
        Ok(Self {
            app,
            entries,
            registry,
        })
    }
}

impl Installation for Table {
    fn options(self: Arc<Self>, paths: &Paths) -> Options {
        let table = self.clone();
        let available = self.clone();
        Options {
            registry: self.registry.clone(),
            clock: Arc::new(crate::product::now),
            policy: Arc::new(move || {
                let mut policy = available.app.policy()?;
                // A saved allow-list must neither advertise absent ids nor authorize
                // a legacy "send again" override through an implicit allow-all policy.
                let ids = available
                    .registry
                    .ids()
                    .into_iter()
                    .filter(|id| {
                        policy
                            .allowed
                            .as_ref()
                            .is_none_or(|allowed| allowed.contains(*id))
                    })
                    .map(str::to_owned)
                    .collect();
                policy.allowed = Some(ids);
                Ok(policy)
            }),
            view: None,
            live: None,
            measured: None,
            catalogs: self.app.catalogs(),
            edges: self.app.edges(paths),
            maker: Arc::new(move |definition, paths| {
                table
                    .entries
                    .iter()
                    .find(|part| part.definition.id == definition.id)
                    .map(|part| (part.make)(paths))
            }),
            tokens: Arc::new(crate::credentials::SystemTokens),
            log: Some(Arc::new(car_watcher::api::log)),
            auto_check: None,
        }
    }
}

impl Parts for Table {
    fn surface(
        &self,
        runtime: &Runtime,
        name: Surface,
        facts: &Value,
    ) -> Result<Option<Value>, HookFailed> {
        car_adv_control::app::answer(
            runtime,
            name,
            facts,
            || {
                Some((
                    self.app.spec(),
                    self.app.application().reader?,
                    self.app.conversations()?,
                ))
            },
            || {
                let (scope, quota) = self.app.displayed_quota()?;
                Some((self.app.spec(), self.app.application().meter?, scope, quota))
            },
        )
        .map_err(|_| HookFailed)
    }
}

/// For a host that already knows the edition. No native fall-through on invalid input.
pub fn for_app(paths: &Paths, product: Arc<dyn Product>) -> Result<AdvancedPlug, RegistryError> {
    let table = Arc::new(Table::select(product)?);
    Ok(AdvancedPlug::for_parts(paths.clone(), table))
}

/// Use in the product's watcher and command factories alongside its standard AppParts.
pub fn plug_in(paths: &Paths, root: &Path, product: Arc<dyn Product>) -> Guarded {
    crate::product::load(
        &crate::product::package_src(root),
        PLUG_API,
        || match for_app(paths, product) {
            Ok(plug) => Box::new(plug),
            Err(_) => Box::new(car_policy::plug::DamagedPlug {
                reason: car_policy::plug::PlugFailure::FactoryFailed,
            }),
        },
    )
}
