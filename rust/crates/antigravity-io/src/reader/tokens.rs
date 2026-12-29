//! Token files are named by a guarded home and a conversation ID. Paths never enter the counts.
use super::Desktop;
use crate::{
    data::{Home, allowed},
    files::{self, Fault, Stamp},
    win,
};
use app_antigravity::{
    listing::Row,
    tokens::{self, Cursor, File, LocalDay},
};
use app_contract::ids::ConversationId;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom},
    os::windows::ffi::OsStrExt,
    path::Path,
};

fn plain(path: &Path) -> Result<(), Fault> {
    for part in path.ancestors() {
        match fs::symlink_metadata(part) {
            Ok(m) if files::is_link(&m) => return Err(Fault::NotPlain),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}

fn sibling(desktop: &Home) -> Option<Home> {
    let path = desktop.root().parent()?.join("antigravity-cli");
    plain(&path).ok()?;
    Home::open(&path).ok()
}

pub fn watched_homes(candidate: &Path, other_sessions: bool) -> Result<Vec<Home>, Fault> {
    plain(candidate)?;
    let desktop = Home::open(candidate)?;
    let other = other_sessions.then(|| sibling(&desktop)).flatten();
    let mut homes = vec![desktop];
    homes.extend(other);
    Ok(homes)
}

fn key(path: &Path) -> Result<String, Fault> {
    let wide: Vec<_> = path.as_os_str().encode_wide().collect();
    let lower = win::lower(&wide)
        .and_then(|v| String::from_utf16(&v).ok())
        .ok_or(Fault::Malformed)?;
    Ok(tokens::file_key(&lower.replace('/', "\\")))
}

pub struct Transcript {
    home: Home,
    id: ConversationId,
    stamp: Stamp,
    pub file: File,
}

pub struct Listing {
    pub files: Vec<Transcript>,
    pub whole: bool,
}

fn inspect(
    home: &Home,
    id: &ConversationId,
    root: &tokens::Root,
    twin: Option<&Home>,
) -> Result<Transcript, Fault> {
    let path = home.transcript(id);
    plain(&path)?;
    let stamp = Stamp::read(&allowed(&path)?)?;
    let file = File {
        key: key(&path)?,
        thread: root.thread.clone(),
        project: root.project.clone(),
        size: stamp.length,
        changed_ns: stamp.changed_ns(),
        identity: stamp.identity_bytes(),
        twin: twin.map(|h| key(&h.transcript(id))).transpose()?,
    };
    Ok(Transcript {
        home: home.clone(),
        id: id.clone(),
        stamp,
        file,
    })
}

impl Desktop<'_> {
    /// CLI rows have already passed that source's ownership checks. Even an old desktop
    /// copy shadows its twin. An incomplete desktop list cannot exclude duplicates.
    pub fn token_transcripts(&self, cli_rows: Option<&[&Row]>, now: f64) -> Result<Listing, Fault> {
        let desktop = self.home();
        plain(desktop.root())?;
        for suffix in ["", "-wal", "-shm", "-journal"] {
            plain(
                &desktop
                    .root()
                    .join(format!("conversation_summaries.db{suffix}")),
            )?;
        }
        let (summaries, whole) = self.listed().map_err(|_| Fault::Malformed)?;
        let rows: Vec<_> = summaries.iter().filter_map(|s| s.row.as_deref()).collect();
        let mut listing = Listing {
            files: Vec::new(),
            whole: whole && rows.len() == summaries.len(),
        };
        let mut catalogue = tokens::Catalogue::default();
        let cli = sibling(desktop);
        for (home, rows, own) in std::iter::once((desktop, rows.as_slice(), true))
            .chain(cli.as_ref().zip(cli_rows).map(|(h, r)| (h, r, false)))
        {
            if !own && !whole {
                break;
            }
            listing.whole &= rows.len() <= tokens::FILES;
            let roots = tokens::roots(rows);
            for row in rows.iter().take(tokens::FILES) {
                let Some(root) = roots.get(&row.conversation) else {
                    continue;
                };
                let Some(id) = ConversationId::read(super::PRODUCT, &row.conversation) else {
                    continue;
                };
                if !catalogue.wants(id.as_str()) {
                    continue;
                }
                let twin = if own { cli.as_ref() } else { None };
                match inspect(home, &id, root, twin) {
                    Ok(t) => {
                        if catalogue.include(id.as_str(), Some(&t.file), now) {
                            listing.files.push(t);
                        }
                    }
                    Err(Fault::NotFound) => {}
                    Err(_) => {
                        listing.whole = false;
                        catalogue.include(id.as_str(), None, now);
                    }
                }
            }
        }
        tokens::newest_first(&mut listing.files, |t| &t.file);
        Ok(listing)
    }
}

#[derive(Default)]
pub struct Pass {
    consumed: u64,
}

impl Pass {
    pub fn remaining(&self) -> u64 {
        tokens::PASS.saturating_sub(self.consumed)
    }

    /// Do not commit a cursor for bytes from a replacement or a file that changed mid-read.
    pub fn read(
        &mut self,
        t: &Transcript,
        known: &BTreeMap<String, Cursor>,
        local: &LocalDay<'_>,
    ) -> Result<tokens::Read, Fault> {
        let path = t.home.transcript(&t.id);
        plain(&path)?;
        let real = allowed(&path)?;
        let mut handle = files::open_growing(&real)?;
        if Stamp::of(&handle)? != t.stamp {
            return Err(Fault::Changed);
        }
        let plan = t.file.plan(known.get(&t.file.key), self.remaining());
        handle.seek(SeekFrom::Start(plan.start))?;
        self.consumed = self.consumed.saturating_add(plan.bytes);
        let mut bytes = vec![0; usize::try_from(plan.bytes).map_err(|_| Fault::TooLarge)?];
        handle.read_exact(&mut bytes)?;
        if Stamp::of(&handle)? != t.stamp || Stamp::read(&real)? != t.stamp {
            return Err(Fault::Changed);
        }
        let after = t.file.after(known);
        plan.read(&t.file, &bytes, local, after)
            .ok_or(Fault::Malformed)
    }
}
