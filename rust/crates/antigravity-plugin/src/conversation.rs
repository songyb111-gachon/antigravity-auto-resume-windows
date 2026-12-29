use antigravity_io::{
    clock::{Clock, SystemClock},
    data::{Home, transcript},
    reader::{Desktop, words::PRODUCT},
    relay::worker::{Asked, Standing},
};
use app_antigravity::models::{Offer, Previous};
use app_contract::{
    evidence::Scope,
    ids::{ConversationId, RootId, SurfaceId},
};
use std::path::Path;

pub fn standing(path: &Path, asked: &Asked) -> Option<Standing> {
    let scope = Scope {
        surface: SurfaceId::lit("desktop"),
        root: RootId::standard(PRODUCT),
    };
    let reader = Desktop::new(scope, Home::open(path).ok()?, &SystemClock);
    Some(reader.standing(asked))
}

/// What the core reserved, after checking its policy and excluding paid use.
/// For a switch the app's own offer rules still have to agree at launch.
pub enum Model<'a> {
    Ordinary,
    Named {
        reserved: &'a str,
        offer: Offer<'a>,
        pick: Option<&'a str>,
        back: Option<Previous<'a>>,
    },
}

pub fn permitted(path: &Path, asked: &Asked, model: Model<'_>) -> Option<bool> {
    let Model::Named {
        reserved,
        mut offer,
        pick,
        back,
    } = model
    else {
        return Some(asked.model.is_none());
    };
    if asked.model.as_deref() != Some(reserved) || asked.record_claim.is_some() {
        return Some(false);
    }
    let home = Home::open(path).ok()?;
    let id = ConversationId::read(PRODUCT, &asked.conversation)?;
    let text = transcript::read(&home, &id).ok()??;
    if !text.parsed.complete || !transcript::is_unchanged(&home, &id, Some(&text)) {
        return None;
    }
    let current = text.parsed.conversation_model.as_deref()?;
    offer.now = SystemClock.wall();
    Some(current == offer.current && offer.accepts(reserved, pick, back))
}
