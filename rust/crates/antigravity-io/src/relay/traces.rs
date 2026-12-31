//! What the files say of one request when nobody is left who remembers the send: the facts for `crash::aftermath`.
use super::{Folders, MAX_NAMES};
use crate::files::{self, Sharing};
use app_antigravity::relay::{
    MAX_RECORD,
    crash::Traces,
    document::Request,
    name::{FileKind, Folder, Reservation, document_file, file_kind},
};

/// Read them in the order in which a request goes its way, so that one that moves on meanwhile is seen further on and never
/// as not begun. `request` is the one that was published: `Draft::publish` makes it again from the kept facts and its
/// `created_at`. `reservation` is `None` where the core cannot name it, and `only_request` is the core's word
/// (`Traces::only_request`).
pub fn read(
    folders: &Folders,
    request: &Request,
    reservation: Option<&Reservation>,
    only_request: bool,
) -> Traces {
    let file = document_file(request.id()).unwrap_or_default();
    let pending = match (
        files::is_there(&folders.requests.join(&file)),
        files::is_there(&folders.legacy.join(&file)),
    ) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    };
    let prefix = format!("{}-", request.id());
    let taken = files::list(&folders.claims, MAX_NAMES)
        .ok()
        .and_then(|(all, whole)| {
            let found = all.iter().any(|one| {
                one.name.starts_with(&prefix)
                    && file_kind(Folder::Claims, &one.name) == Some(FileKind::Taken)
            });
            (found || whole).then_some(found)
        });
    let claim = folders.claims.join(request.id());
    let marked = files::is_there(&claim);
    let durable = std::fs::symlink_metadata(&claim).is_ok_and(|meta| {
        meta.is_file() && !files::is_link(&meta) && meta.permissions().readonly()
    });
    let attempted = reservation
        .and_then(|reservation| files::is_there(&folders.claims.join(reservation.marker_file())));
    let answer = files::read(&folders.results.join(&file), MAX_RECORD, Sharing::Everyone)
        .ok()
        .and_then(|raw| request.read_answer(&raw))
        .map(|end| app_antigravity::relay::watcher::confirmed(end, durable, false));
    Traces {
        pending,
        taken,
        marked,
        attempted,
        answer,
        only_request,
    }
}
