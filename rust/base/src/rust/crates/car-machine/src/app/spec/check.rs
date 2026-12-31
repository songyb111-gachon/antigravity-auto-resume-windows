//! Whether a product's tables agree with themselves and with what its application can do. Every error is reported, not the
//! first alone.

use super::{
    Ability, ActionKind, Edition, FailureKind, Form, Integration, Lifetime, Origin, Ownership,
    Spec, UNKNOWN_CATEGORY,
};
use crate::app::ids::{EvidenceId, is_word};
use crate::app::traits::Application;
use std::fmt;

/// Which table an error is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    Product,
    Identities,
    Failures,
    Quotas,
    Kinds,
    Routes,
    Features,
    Integration,
    Evidence,
}

/// What is wrong with an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecFault {
    BadWord,
    Duplicate,
    /// The identity table is another product's.
    AnotherProduct,
    /// No text has this form.
    EmptyForm,
    /// One text has two of the forms.
    OverlappingForms,
    /// `unknown` is missing, or means something else than unknown.
    UnknownNotUnknown,
    /// Something can be used up, and no table says what.
    NoQuota,
    ZeroLength,
    /// What must be left before a request ends is all the time it has.
    NoTimeToAct,
    /// A route or feature needs nothing to be seen, so nothing could hold it back.
    NoEvidence,
    /// The part's `probe` does not answer for it.
    UndeclaredEvidence,
    /// The act needs a relay or hook that this product does not install.
    NotInstalled,
    /// A hook's answer cannot wait.
    HookMustAnswerAtOnce,
    /// A message never arrives this way.
    NotAnArrival,
    /// No route can act on a conversation that somebody else has, or that is gone.
    NotAnOwner,
    /// There are routes, and no kind of conversation is ever watched.
    NothingWatched,
    /// The application declares that it has no such part.
    AbsentAbility,
}

impl SpecFault {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BadWord => "bad_word",
            Self::Duplicate => "duplicate",
            Self::AnotherProduct => "another_product",
            Self::EmptyForm => "empty_form",
            Self::OverlappingForms => "overlapping_forms",
            Self::UnknownNotUnknown => "unknown_not_unknown",
            Self::NoQuota => "no_quota",
            Self::ZeroLength => "zero_length",
            Self::NoTimeToAct => "no_time_to_act",
            Self::NoEvidence => "no_evidence",
            Self::UndeclaredEvidence => "undeclared_evidence",
            Self::NotInstalled => "not_installed",
            Self::HookMustAnswerAtOnce => "hook_must_answer_at_once",
            Self::NotAnArrival => "not_an_arrival",
            Self::NotAnOwner => "not_an_owner",
            Self::NothingWatched => "nothing_watched",
            Self::AbsentAbility => "absent_ability",
        }
    }
}

/// One thing that is wrong, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecError {
    pub table: Table,
    pub entry: String,
    pub fault: SpecFault,
}

impl fmt::Display for SpecError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            table,
            entry,
            fault,
        } = self;
        write!(formatter, "{table:?} {entry}: {}", fault.as_str())
    }
}

struct Errors(Vec<SpecError>);

impl Errors {
    fn when(&mut self, wrong: bool, table: Table, entry: &str, fault: SpecFault) {
        if wrong {
            self.0.push(SpecError {
                table,
                entry: entry.to_owned(),
                fault,
            });
        }
    }

    /// Every entry is a word and stands once; a second copy is named each time it comes.
    fn words<'a>(&mut self, table: Table, words: impl Iterator<Item = &'a str>) {
        let mut seen = Vec::new();
        for word in words {
            self.when(!is_word(word), table, word, SpecFault::BadWord);
            self.when(seen.contains(&word), table, word, SpecFault::Duplicate);
            seen.push(word);
        }
    }

    fn evidence(&mut self, spec: &Spec, table: Table, entry: &str, wanted: &[EvidenceId]) {
        self.when(wanted.is_empty(), table, entry, SpecFault::NoEvidence);
        for id in wanted {
            let undeclared = !spec.evidence.contains(id);
            let named = format!("{entry}/{id}");
            self.when(undeclared, table, &named, SpecFault::UndeclaredEvidence);
        }
    }
}

/// Whether any text has this form.
fn possible(form: Form) -> bool {
    form.overlaps(form)
}

/// Every error in the tables; none is what a build needs.
pub fn validate(spec: &Spec) -> Vec<SpecError> {
    use SpecFault::*;
    let mut errors = Errors(Vec::new());
    let (product, ids) = (spec.product, spec.identities);
    for text in [product.name, product.app, product.repository] {
        errors.when(text.trim().is_empty(), Table::Product, text, BadWord);
    }
    let slug = ids.product.slug();
    let mixed = ids.product != product.id;
    errors.when(mixed, Table::Identities, slug, AnotherProduct);
    for form in ids.roots.iter().chain(&ids.account).chain(&ids.receipt) {
        let named = format!("{form:?}");
        errors.when(!possible(*form), Table::Identities, &named, EmptyForm);
    }
    for (at, form) in ids.roots.iter().enumerate() {
        for later in ids.roots.iter().skip(at + 1) {
            let named = format!("{form:?}/{later:?}");
            let both = form.overlaps(*later);
            errors.when(both, Table::Identities, &named, OverlappingForms);
        }
    }

    let categories = spec.failures.iter().map(|rule| rule.category.as_str());
    errors.words(Table::Failures, categories);
    let unknown = |kind| kind == FailureKind::Unknown;
    let mut rules = spec.failures.iter();
    let placed = rules.any(|rule| rule.category == UNKNOWN_CATEGORY && unknown(rule.kind));
    let word = UNKNOWN_CATEGORY;
    errors.when(!placed, Table::Failures, word.as_str(), UnknownNotUnknown);
    for rule in spec.failures {
        let bare = rule.kind == FailureKind::Limit && spec.quotas.is_empty();
        errors.when(bare, Table::Failures, rule.category.as_str(), NoQuota);
    }

    let pools = spec.quotas.iter().map(|quota| quota.pool.as_str());
    errors.words(Table::Quotas, pools);
    for quota in spec.quotas {
        errors.words(
            Table::Quotas,
            quota.windows.iter().map(|one| one.id.as_str()),
        );
        for window in quota.windows {
            let zero = window.span.is_some_and(|span| span.is_zero());
            errors.when(zero, Table::Quotas, window.id.as_str(), ZeroLength);
        }
    }

    let kinds = spec.kinds.iter().map(|kind| kind.id.as_str());
    errors.words(Table::Kinds, kinds);
    let blind = spec.kinds.iter().all(|kind| kind.watched.is_none());
    let blind = blind && !spec.routes.is_empty();
    errors.when(blind, Table::Kinds, product.name, NothingWatched);

    errors.words(
        Table::Evidence,
        spec.evidence.iter().map(EvidenceId::as_str),
    );
    errors.words(
        Table::Routes,
        spec.routes.iter().map(|route| route.id.as_str()),
    );
    for route in spec.routes {
        let id = route.id.as_str();
        let mut route_error = |wrong, fault| errors.when(wrong, Table::Routes, id, fault);
        route_error(!is_word(route.surface.as_str()), BadWord);
        let needed = match route.action {
            ActionKind::PublishRelay => Some(Integration::Relay),
            ActionKind::ReplyToHook => Some(Integration::Hook),
            ActionKind::StartProcess | ActionKind::WriteRequest => None,
        };
        let missing = needed.is_some_and(|piece| !spec.integration.contains(&piece));
        route_error(missing, NotInstalled);
        let hook = route.action == ActionKind::ReplyToHook;
        let waits = route.lifetime != Lifetime::AtTheStop;
        route_error(hook && waits, HookMustAnswerAtOnce);
        let zero = route.lifetime == Lifetime::Expires(std::time::Duration::ZERO);
        let no_room = route.words && route.max_chars == 0;
        let times = [route.look_age, route.reply_wait, route.time_left];
        let no_time = times.iter().flatten().any(|time| time.is_zero());
        route_error(zero || no_room || no_time, ZeroLength);
        let too_much = matches!((route.lifetime, route.time_left),
            (Lifetime::Expires(life), Some(left)) if left >= life);
        route_error(too_much, NoTimeToAct);
        let owned = matches!(route.owner, Ownership::Exact | Ownership::Closed);
        route_error(!owned, NotAnOwner);
        let arrives = matches!(route.arrives_as, Origin::User | Origin::OwnRelay);
        route_error(!arrives, NotAnArrival);
        route_error(spec.quotas.is_empty(), NoQuota);
        errors.evidence(spec, Table::Routes, id, route.evidence);
    }

    errors.words(
        Table::Features,
        spec.features.iter().map(|feature| feature.id.as_str()),
    );
    for feature in spec.features {
        let id = feature.id.as_str();
        // Reading and showing needs no measured evidence; whatever sends does.
        if feature.needs.contains(&Ability::Send) || !feature.evidence.is_empty() {
            errors.evidence(spec, Table::Features, id, feature.evidence);
        }
    }
    for (at, piece) in spec.integration.iter().enumerate() {
        let twice = spec.integration.iter().skip(at + 1).any(|p| p == piece);
        let named = format!("{piece:?}");
        errors.when(twice, Table::Integration, &named, Duplicate);
    }
    errors.0
}

/// Every route and feature of `edition` that needs a part `application` declares absent.
pub fn absent(spec: &Spec, edition: Edition, application: &Application<'_>) -> Vec<SpecError> {
    let has = |ability: Ability| match ability {
        Ability::Read => application.reader.is_some(),
        Ability::Send => application.sender.is_some(),
        Ability::Meter => application.meter.is_some(),
        Ability::Pending => application.pending.is_some(),
        Ability::Activity => application.activity.is_some(),
    };
    let built = |of: Edition| of == Edition::Standard || edition == Edition::Advanced;
    let mut errors = Errors(Vec::new());
    for route in spec.routes.iter().filter(|route| built(route.edition)) {
        let waits = route.lifetime == Lifetime::UntilWithdrawn;
        let needs = [Ability::Read, Ability::Send, Ability::Meter];
        for ability in needs.into_iter().chain(waits.then_some(Ability::Pending)) {
            let named = format!("{}/{ability:?}", route.id);
            let missing = !has(ability);
            errors.when(missing, Table::Routes, &named, SpecFault::AbsentAbility);
        }
    }
    for feature in spec.features.iter().filter(|one| built(one.edition)) {
        for ability in feature.needs {
            let named = format!("{}/{ability:?}", feature.id);
            let missing = !has(*ability);
            errors.when(missing, Table::Features, &named, SpecFault::AbsentAbility);
        }
    }
    errors.0
}
