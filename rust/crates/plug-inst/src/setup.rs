//! The outer installer can still fail after the folder swap. Bind its undo
//! to one publication, including when the publisher never returned an answer.
use super::*;
use package::Installed;

pub(super) struct Change<'a> {
    pub site: &'a Site,
    pub beside: bool,
    pub old: Option<Installed>,
    pub incoming: Option<Image<'a>>,
    pub scope: Option<&'a str>,
    pub helper: Option<Helper>,
    pub edit: Option<Edit>,
}

pub(super) struct Image<'a> {
    files: &'a Payload,
    metadata: Option<Manifest>,
    pub mark: String,
}

impl<'a> Image<'a> {
    pub(super) fn prepare(
        site: &Site,
        files: &'a Payload,
        old: &Option<Installed>,
        group: bool,
        force: bool,
        edit: bool,
    ) -> Result<Option<Self>> {
        let m = Manifest::new(site, files, group)?;
        let stamp = m.stamp()?;
        if let Some(prior) = old {
            require(
                force || version(&m.version)? >= version(&prior.manifest.version)?,
                "downgrade requires force",
            )?;
            if prior.mark == stamp && prior.changed.is_empty() && !edit {
                return Ok(None);
            }
        }
        Ok(Some(Self {
            files,
            mark: stamp,
            metadata: Some(m),
        }))
    }
}

pub(super) fn stage(
    site: &Site,
    draft: &Path,
    image: &Image<'_>,
    event: &impl Fn(&str),
) -> Result<()> {
    let path = draft.join("next");
    fs::create_dir(&path)?;
    let _pin = directory(&path)?;
    for (name, data) in image.files {
        disk::put(&path, name, data)?;
        event("file");
    }
    // An undo brings back even an unmarked release exactly as it was.
    if let Some(m) = &image.metadata {
        m.publish_metadata(&path)?;
    }
    let copy =
        inspect_old(site, &path, &[], Some(&image.mark))?.ok_or_else(|| bad("missing stage"))?;
    require(
        copy.changed.is_empty() && copy.mark == image.mark,
        "incomplete stage",
    )?;
    event("staged");
    Ok(())
}

/// Read one file under plain local parents, including for preflight before
/// the private journal directory exists.
pub fn plain_file(path: &Path) -> Result<Vec<u8>> {
    disk::absolute(path)?;
    windows::local_drive(path)?;
    let _pins = disk::pin(path.parent().ok_or_else(|| bad("missing parent"))?)?;
    read(path, disk::TOTAL)
}

/// Only comparison may use a short name. All writes keep the verified
/// installation path and the normal restrictions on its spelling.
pub fn same_directory(home: &Path, recorded: &Path) -> Result<bool> {
    let home_pins = disk::pin(home)?;
    let spelling = text(recorded)?.replace('/', "\\");
    let pins = disk::comparison_pins(Path::new(spelling.trim_end_matches('\\')))?;
    let id =
        |pins: &[File]| windows::identity(pins.last().ok_or_else(|| bad("missing directory"))?);
    Ok(id(&home_pins)? == id(&pins)?)
}

fn parents(path: &Path, create: bool, event: &impl Fn(&str)) -> Result<Option<Vec<File>>> {
    disk::absolute(path)?;
    windows::local_drive(path)?;
    let mut pins = vec![];
    for part in path
        .ancestors()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .skip(1)
    {
        if !exists(part)? {
            if !create {
                return Ok(None);
            }
            fs::create_dir(part)?;
            event("directory");
        }
        pins.push(directory(part)?);
    }
    Ok(Some(pins))
}

/// Exactly the tree the caller examined. A different binding or a later
/// edit invalidates even a request to remove the plugin.
pub struct Review(Option<Installed>);

impl Review {
    pub fn version(&self) -> Option<&str> {
        self.0.as_ref().map(|old| old.manifest.version.as_str())
    }

    pub fn matches(&self, name: &str, bytes: &[u8]) -> Result<bool> {
        let hash = digest(bytes)?;
        Ok(self.0.as_ref().and_then(|v| v.manifest.files.get(name)) == Some(&hash))
    }
}

fn unchanged(old: &Option<Installed>) -> Result<()> {
    if let Some(v) = old
        && !v.changed.is_empty()
    {
        return Err(package::edited(&v.changed));
    }
    Ok(())
}

fn mark(old: &Option<Installed>) -> Option<&str> {
    old.as_ref().map(|v| v.mark.as_str())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    scope: String,
    plan: Plan,
}

const CURRENT: &str = "setup.json";

fn receipt(site: &Site) -> Result<Option<Receipt>> {
    let Some(bytes) = current(&site.state.join(CURRENT))? else {
        return Ok(None);
    };
    let receipt: Receipt = decode(&bytes)?;
    let plan = &receipt.plan;
    require(
        plan.id.len() == 64
            && plan.id.bytes().all(|c| c.is_ascii_hexdigit())
            && !plan.edit
            && plan.settings.is_none()
            && plan.changed.is_empty()
            && plan.new.is_some()
            && encode(&receipt)? == bytes,
        "invalid setup receipt",
    )?;
    Ok(Some(receipt))
}

// Only under publisher.lock. A moved store must never be opened from
// a receipt, even if both installations used the same publication ID.
fn retire(site: &Site) -> Result<()> {
    if let Some(old) = receipt(site)? {
        let path = site.state.join(CURRENT);
        if old.plan.target != site.target() {
            let name = format!("retired-{}.json", windows::random_id()?);
            move_to(&path, &site.state.join(name), false)?;
        } else {
            windows::discard(history::reserve(&path, false)?)?;
        }
    }
    Ok(())
}

pub(super) fn remember(
    site: &Site,
    draft: &Path,
    scope: &str,
    plan: &Plan,
    event: &impl Fn(&str),
) -> Result<()> {
    let replace = match receipt(site)? {
        Some(old) if old.plan.target != site.target() => {
            retire(site)?;
            false
        }
        prior => prior.is_some(),
    };
    // Antigravity has no settings edit. Use the draft's one replacement
    // slot so retention recognizes even a half-written receipt after a cut.
    let path = draft.join("replacement");
    write(
        &path,
        &encode(&Receipt {
            scope: digest(scope.as_bytes())?,
            plan: plan.clone(),
        })?,
    )?;
    event("receipt");
    move_to(&path, &site.state.join(CURRENT), replace)?;
    event("remembered");
    Ok(())
}

fn resume(site: &Site, event: &impl Fn(&str)) -> Result<()> {
    if let Some(previous) = recover(site, event)? {
        if let Some(error) = previous.untidy {
            return Err(error);
        }
        require(!previous.aside, "previous publication needs attention")?;
    }
    Ok(())
}

pub(super) fn across(site: &Site) -> bool {
    let drive = |p: &Path| p.components().next().map(|c| c.as_os_str().to_owned());
    drive(&site.parent) != drive(&site.state)
}

impl Site {
    pub fn review(&self, originals: &[Original]) -> Result<Review> {
        require(
            matches!(self.product, Product::Antigravity),
            "wrong product",
        )?;
        let Some(_pins) = parents(&self.parent, false, &|_| {})? else {
            return Ok(Review(None));
        };
        let old = at_place(self, originals, None)?;
        unchanged(&old)?;
        Ok(Review(old))
    }

    /// Authorization by descriptor and relay binding stays with the
    /// caller. An edited review can only be used for withdrawal.
    pub fn review_removal(&self, originals: &[Original]) -> Result<Review> {
        match self.review(originals) {
            Err(e) if cause(&e) == Cause::Foreign => {
                let _pins = disk::pin(&self.parent)?;
                Ok(Review(Some(package::removal_snapshot(
                    self,
                    &self.target(),
                )?)))
            }
            result => result,
        }
    }

    /// A foreign occupant or a missing store needs no plugin transaction.
    pub fn end_publication(&self) -> Result<()> {
        require(
            matches!(self.product, Product::Antigravity),
            "wrong product",
        )?;
        if let Some(_pins) = parents(&self.state, false, &|_| {})? {
            let _lock = disk::lock(&self.state.join("publisher.lock"))?;
            require(
                !exists(&self.state.join("active"))?,
                "unfinished publication",
            )?;
            retire(self)?;
        }
        Ok(())
    }

    /// Pass a fresh setup id for each publication. None removes the reviewed
    /// tree. There is no force option and no process to stop.
    pub fn publish_reviewed(
        &self,
        review: Review,
        update: Option<(&Payload, &str)>,
        event: impl Fn(&str),
    ) -> Result<Outcome> {
        self.publish_on(review, update, across(self), event)
    }

    pub(crate) fn publish_on(
        &self,
        review: Review,
        update: Option<(&Payload, &str)>,
        beside: bool,
        event: impl Fn(&str),
    ) -> Result<Outcome> {
        require(
            matches!(self.product, Product::Antigravity),
            "wrong product",
        )?;
        let installing = update.is_some();
        let state = parents(&self.state, installing || review.0.is_some(), &event)?;
        let parent = parents(&self.parent, installing, &event)?;
        if state.is_none() || parent.is_none() {
            require(
                !installing
                    && review.0.is_none()
                    && (state.is_none() || !exists(&self.state.join("active"))?),
                "missing root",
            )?;
            self.end_publication()?;
            return Ok(Outcome::default());
        }
        let _pins = roots(self, beside)?;
        resume(self, &event)?;
        let old = at_place(self, &[], mark(&review.0))?;
        // A normal review admits no edits, even during removal. Only
        // an explicit removal snapshot covers the exact edited bytes.
        if installing || !mark(&review.0).is_some_and(|s| s.starts_with("edited-v1 ")) {
            unchanged(&old)?;
        }
        require(mark(&old) == mark(&review.0), "plugin changed since check")?;
        let (incoming, scope) = if let Some((files, id)) = update {
            require(!id.is_empty(), "missing setup id")?;
            let Some(image) = Image::prepare(self, files, &old, false, true, false)? else {
                retire(self)?;
                return Ok(Outcome::default());
            };
            (Some(image), Some(id))
        } else {
            retire(self)?;
            if old.is_none() {
                return Ok(Outcome::default());
            }
            (None, None)
        };
        let mut out = Outcome::default();
        let result = Change {
            site: self,
            beside,
            old,
            incoming,
            scope,
            helper: None,
            edit: None,
        }
        .finish(&mut out, &event);
        history::prune(self, out.archive.as_deref(), &mut out.kept);
        result.map(|()| out)
    }

    /// A draft may not even have reached its journal. Never select the
    /// newest backup by date or undo another installer's successful run.
    pub fn restore_publication(&self, scope: &str, event: impl Fn(&str)) -> Result<()> {
        require(
            matches!(self.product, Product::Antigravity),
            "wrong product",
        )?;
        let Some(_state) = parents(&self.state, false, &event)? else {
            return Ok(());
        };
        let Some(received) = receipt(self)? else {
            return Ok(());
        };
        if received.plan.target != self.target() {
            // The store may no longer exist. Only lock the state folder
            // and check that we still have the same obsolete receipt.
            let _lock = disk::lock(&self.state.join("publisher.lock"))?;
            if receipt(self)?.is_some_and(|now| {
                now.plan.id == received.plan.id && now.plan.target != self.target()
            }) {
                retire(self)?;
            }
            return Ok(());
        }
        if received.scope != digest(scope.as_bytes())? {
            return Ok(());
        }
        let plan = received.plan;
        let _pins = roots(self, plan.beside)?;
        require(
            receipt(self)?.is_some_and(|now| now.scope == received.scope && now.plan.id == plan.id),
            "setup changed",
        )?;
        resume(self, &event)?;
        let old = at_place(self, &[], plan.old.as_deref())?;
        unchanged(&old)?;
        if mark(&old) == plan.old.as_deref() {
            return Ok(());
        }
        require(mark(&old) == plan.new.as_deref(), "different plugin")?;
        let saved = self.state.join(format!("done-{}", plan.id));
        let _dir = directory(&saved)?;
        require(
            encode(&read_plan(self, &saved)?)? == encode(&plan)?,
            "different backup",
        )?;
        let files;
        let incoming = if let Some(expected) = plan.old {
            files = previous(self, &saved.join("previous"), &expected)?;
            Some(Image {
                files: &files,
                metadata: None,
                mark: expected,
            })
        } else {
            None
        };
        let mut out = Outcome::default();
        let result = Change {
            site: self,
            beside: plan.beside,
            old,
            incoming,
            scope: None,
            helper: None,
            edit: None,
        }
        .finish(&mut out, &event);
        history::prune(self, out.archive.as_deref(), &mut out.kept);
        result
    }
}

fn previous(site: &Site, path: &Path, expected: &str) -> Result<Payload> {
    let _held = directory(path)?;
    let copy =
        inspect_old(site, path, &[], Some(expected))?.ok_or_else(|| bad("missing backup"))?;
    require(
        copy.mark == expected && copy.changed.is_empty(),
        "backup changed",
    )?;
    let mut files = Payload::new();
    let mut left = disk::TOTAL;
    for (name, hash) in copy.manifest.files {
        disk::relative(&name)?;
        let file = path.join(&name);
        // Pin each nested parent without interpreting a manifest path as a root.
        let mut pins = Vec::new();
        let mut folder = path.to_owned();
        for part in name
            .rsplit_once('/')
            .into_iter()
            .flat_map(|(head, _)| head.split('/'))
        {
            folder.push(part);
            pins.push(directory(&folder)?);
        }
        let bytes = read(&file, left)?;
        left = left.saturating_sub(bytes.len());
        require(digest(&bytes)? == hash, "backup changed")?;
        files.insert(name, bytes);
    }
    if !expected.starts_with("python-v1 ") {
        for name in [package::INDEX, package::MARK] {
            files.insert(name.to_owned(), read(&path.join(name), LIMIT)?);
        }
    }
    Ok(files)
}
