use super::*;
#[path = "history.rs"]
mod history;
use disk::{LIMIT, directory, exists, read, write};
use package::{Manifest, inspect, inspect_old, version};
use windows::{digest, move_to};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    id: String,
    target: PathBuf,
    settings: Option<PathBuf>,
    old: Option<String>,
    new: Option<String>,
    edit: bool,
    changed: Vec<String>,
}

fn disjoint(a: &Path, b: &Path) -> Result<()> {
    let a = PathBuf::from(text(a)?.to_uppercase());
    let b = PathBuf::from(text(b)?.to_uppercase());
    require(
        !a.starts_with(&b) && !b.starts_with(&a),
        "overlapping paths",
    )
}

fn roots(site: &Site) -> Result<Vec<File>> {
    let mut held = disk::pin(&site.parent)?;
    held.extend(disk::pin(&site.state)?);
    disjoint(&site.state, &site.target())?;
    let drive = |p: &Path| p.components().next().map(|c| c.as_os_str().to_owned());
    require(
        drive(&site.parent) == drive(&site.state),
        "different volumes",
    )?;
    require(
        site.product.spec().setting.is_some() == site.settings.is_some(),
        "settings argument",
    )?;
    if let Some(path) = &site.settings {
        disk::absolute(path)?;
        require(
            path.file_name().is_some_and(|n| n == "settings.json")
                && drive(path) == drive(&site.state),
            "settings path",
        )?;
        disjoint(path, &site.target())?;
        disjoint(path, &site.state)?;
        held.extend(disk::pin(
            path.parent().ok_or_else(|| bad("settings parent"))?,
        )?);
    }
    held.push(disk::lock(&site.state.join("publisher.lock"))?);
    Ok(held)
}

fn current(path: &Path) -> Result<Option<Vec<u8>>> {
    if exists(path)? {
        Ok(Some(read(path, LIMIT)?))
    } else {
        Ok(None)
    }
}

struct Edit {
    before: Option<Vec<u8>>,
    after: Vec<u8>,
}
fn prepare(site: &Site, owned: Option<bool>, install: bool) -> Result<(Option<Edit>, bool)> {
    let (Some(path), Some(key)) = (&site.settings, site.product.spec().setting) else {
        return Ok((None, false));
    };
    let before = current(path)?;
    let original = before.as_deref().unwrap_or(b"{}");
    let (after, group) = settings::edit(original.to_vec(), key, owned, install)?;
    if after == original {
        return Ok((None, group));
    }
    Ok((Some(Edit { before, after }), group))
}

fn archive(site: &Site, p: &Plan, committed: bool) -> Result<PathBuf> {
    let status = if committed { "done" } else { "reverted" };
    require(
        p.id.len() == 64 && p.id.bytes().all(|b| b.is_ascii_hexdigit()),
        "run id",
    )?;
    let history = site.state.join(format!("{status}-{}", p.id));
    move_to(&site.state.join("active"), &history, false)?;
    Ok(history)
}

fn read_plan(site: &Site, folder: &Path) -> Result<Plan> {
    let data = read(&folder.join("plan.json"), 16 * LIMIT)?;
    let plan: Plan = decode(&data)?;
    require(
        plan.target == site.target()
            && plan.settings == site.settings
            && encode(&plan)? == data
            && (plan.old.is_some() || plan.new.is_some())
            && plan.id.len() == 64
            && plan.id.bytes().all(|b| b.is_ascii_hexdigit()),
        "wrong journal",
    )?;
    Ok(plan)
}

// The last move consumes the replacement file. A crash before it leaves the
// original settings untouched. Without an edit, archiving is the commit point.
fn recover(site: &Site, event: &impl Fn(&str), kept: &mut Vec<PathBuf>) -> Result<Option<PathBuf>> {
    let active = site.state.join("active");
    if !exists(&active)? {
        return Ok(None);
    }
    let held = directory(&active)?;
    let plan = read_plan(site, &active)?;
    let old = active.join("previous");
    let new = active.join("next");
    let committed = plan.edit && !exists(&active.join("replacement"))?;
    if !committed {
        if plan.new.is_some() && !exists(&new)? {
            let live = inspect(site, &site.target())?.ok_or_else(|| bad("missing publication"))?;
            require(Some(live.mark) == plan.new, "unexpected publication")?;
            move_to(&site.target(), &new, false)?;
            event("withdrew");
        }
        if exists(&old)? {
            let prior = inspect_old(site, &old, &[], plan.old.as_deref())?
                .ok_or_else(|| bad("missing previous"))?;
            require(Some(prior.mark) == plan.old, "unexpected previous")?;
            move_to(&old, &site.target(), false)?;
            event("restored");
        }
    }
    drop(held);
    let result = archive(site, &plan, committed)?;
    if committed {
        history::prune(site, &result, kept);
    }
    event("recovered");
    Ok(Some(result))
}

fn fresh(site: &Site) -> Result<(String, PathBuf)> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?;
    let id = digest(format!("{}:{}", std::process::id(), now.as_nanos()).as_bytes())?;
    let draft = site.state.join(format!("draft-{id}"));
    fs::create_dir(&draft)?;
    Ok((id, draft))
}

fn stage(
    site: &Site,
    draft: &Path,
    files: &Payload,
    m: &Manifest,
    event: &impl Fn(&str),
) -> Result<()> {
    let path = draft.join("next");
    fs::create_dir(&path)?;
    let _pin = directory(&path)?;
    for (name, data) in files {
        disk::put(&path, name, data)?;
        event("file");
    }
    m.publish_metadata(&path)?;
    let copy = inspect(site, &path)?.ok_or_else(|| bad("missing stage"))?;
    require(
        copy.changed.is_empty() && copy.mark == m.stamp()?,
        "incomplete stage",
    )?;
    event("staged");
    Ok(())
}

// Share one wait across the moves. Recheck the source on every try, and
// never repeat a move that succeeded or stop the helper a second time.
#[derive(Default)]
struct SwapWait(Option<std::time::Instant>);

impl SwapWait {
    fn retry(&mut self, mut step: impl FnMut() -> Result<()>) -> Result<()> {
        use std::time::{Duration, Instant};
        loop {
            match step() {
                Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                    let start = self.0.get_or_insert_with(Instant::now);
                    let left = Duration::from_secs(5).saturating_sub(start.elapsed());
                    if left.is_zero() {
                        return Err(e);
                    }
                    std::thread::sleep(left.min(Duration::from_millis(100)));
                }
                other => return other,
            }
        }
    }
}

fn swap(site: &Site, plan: &Plan, edit: Option<&Edit>, event: &impl Fn(&str)) -> Result<()> {
    let active = site.state.join("active");
    let _held = directory(&active)?;
    let target = site.target();
    let mut wait = SwapWait::default();
    wait.retry(|| {
        let live = inspect_old(site, &target, &[], plan.old.as_deref())?;
        if let Some(current) = &live
            && !current.changed.is_empty()
            && current.changed != plan.changed
        {
            return Err(package::edited(&current.changed));
        }
        require(
            live.as_ref().map(|v| &v.mark) == plan.old.as_ref()
                && live.is_none_or(|v| v.changed == plan.changed),
            "plugin changed during setup",
        )?;
        if plan.old.is_some() {
            move_to(&target, &active.join("previous"), false)?;
        }
        Ok(())
    })?;
    if plan.old.is_some() {
        event("parked");
    }
    if plan.new.is_some() {
        let next = active.join("next");
        wait.retry(|| {
            let staged = inspect(site, &next)?.ok_or_else(|| bad("missing stage"))?;
            require(
                staged.changed.is_empty() && Some(staged.mark) == plan.new,
                "stage changed",
            )?;
            move_to(&next, &target, false)
        })?;
        event("published");
    }
    if let (Some(edit), Some(path)) = (edit, &site.settings) {
        let replacement = active.join("replacement");
        wait.retry(|| {
            require(
                read(&replacement, LIMIT)? == edit.after && current(path)? == edit.before,
                "settings changed during setup",
            )?;
            move_to(&replacement, path, edit.before.is_some())
        })?;
        event("replaced");
    }
    Ok(())
}

pub fn run(
    site: &Site,
    action: Action<'_>,
    helper: Option<Helper>,
    originals: &[Original],
    event: impl Fn(&str),
) -> Result<Outcome> {
    let _pins = roots(site)?;
    let mut out = Outcome::default();
    out.recovered = recover(site, &event, &mut out.kept)?;
    let target = site.target();
    let old = inspect_old(site, &target, originals, None)?;
    if matches!(action, Action::Install { force: false, .. })
        && let Some(prior) = &old
        && !prior.changed.is_empty()
    {
        return Err(package::edited(&prior.changed));
    }
    let install = matches!(action, Action::Install { .. });
    if old.is_none() && !install {
        return Ok(out);
    }
    let (edit, group) = prepare(site, old.as_ref().map(|o| o.manifest.group), install)?;
    let incoming = match action {
        Action::Install { files, force } => {
            let m = Manifest::new(site, files, group)?;
            if let Some(prior) = &old {
                require(
                    force || version(&m.version)? >= version(&prior.manifest.version)?,
                    "downgrade requires force",
                )?;
                if prior.mark == m.stamp()? && prior.changed.is_empty() && edit.is_none() {
                    return Ok(out);
                }
            }
            Some((files, m))
        }
        Action::Uninstall => None,
    };
    let (id, draft) = fresh(site)?;
    let held = directory(&draft)?;
    event("draft");
    if let Some((files, m)) = &incoming {
        stage(site, &draft, files, m, &event)?;
    }
    let backup = edit.as_ref().and_then(|e| e.before.as_ref());
    if let Some(data) = backup {
        write(&draft.join("settings.before"), data)?;
        event("copied");
    }
    if let Some(e) = &edit {
        write(&draft.join("replacement"), &e.after)?;
        event("prepared");
    }
    let plan = Plan {
        id,
        target: target.clone(),
        settings: site.settings.clone(),
        old: old.as_ref().map(|o| o.mark.clone()),
        new: incoming.as_ref().map(|(_, m)| m.stamp()).transpose()?,
        changed: old.as_ref().map(|o| o.changed.clone()).unwrap_or_default(),
        edit: edit.is_some(),
    };
    write(&draft.join("plan.json"), &encode(&plan)?)?;
    event("planned");
    drop(held);
    move_to(&draft, &site.state.join("active"), false)?;
    event("armed");
    let publish = || -> Result<()> {
        if let Some(helper) = helper {
            let prior = old.as_ref().ok_or_else(|| bad("no old helper"))?;
            let name = site.product.spec().helper;
            let _target = directory(&target)?;
            let path = target.join(name);
            let hash = digest(&read(&path, disk::TOTAL)?)?;
            require(
                prior.manifest.files.get(name) == Some(&hash),
                "unowned helper",
            )?;
            windows::stop(helper, &path)?;
            event("stopped");
        }
        swap(site, &plan, edit.as_ref(), &event)
    };
    if let Err(e) = publish() {
        recover(site, &event, &mut out.kept)?;
        return Err(e);
    }
    let history = archive(site, &plan, true)?;
    history::prune(site, &history, &mut out.kept);
    event("committed");
    out.changed = plan.changed;
    out.settings_copy = backup.map(|_| history.join("settings.before"));
    out.archive = Some(history);
    Ok(out)
}
