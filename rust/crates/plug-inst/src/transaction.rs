use super::*;
#[path = "beside.rs"]
mod beside;
#[path = "history.rs"]
mod history;
use disk::{LIMIT, directory, exists, read, write};
use package::{Manifest, inspect, inspect_old, version};
use windows::{digest, move_to};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    beside: bool,
    id: String,
    target: PathBuf,
    settings: Option<PathBuf>,
    old: Option<String>,
    new: Option<String>,
    edit: bool,
    changed: Vec<String>,
}

#[path = "roots.rs"]
mod roots;
use roots::roots;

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

fn archive(site: &Site, id: &str, committed: bool, wait: &mut SwapWait) -> Result<PathBuf> {
    let status = if committed { "done" } else { "reverted" };
    let history = site.state.join(format!("{status}-{id}"));
    wait.retry(|| move_to(&site.state.join("active"), &history, false))?;
    Ok(history)
}

fn read_plan(site: &Site, folder: &Path) -> Result<Plan> {
    let data = read(&folder.join("plan.json"), 16 * LIMIT)?;
    let plan: Plan = decode(&data)?;
    require(
        plan.target == site.target()
            && (!plan.beside || matches!(site.product, Product::Antigravity))
            && plan.settings == site.settings
            && encode(&plan)? == data
            && (plan.old.is_some() || plan.new.is_some())
            && plan.id.len() == 64
            && plan.id.bytes().all(|b| b.is_ascii_hexdigit()),
        "wrong journal",
    )?;
    Ok(plan)
}

struct Recovered {
    /// Where the unfinished step is now.
    archive: PathBuf,
    /// It fitted no longer and was set aside as it was.
    aside: bool,
    uninstalled: bool,
    /// The person's changed files that a finished step took away, not named yet.
    changed: Vec<String>,
    /// It is finished, only its folder could not be moved away yet.
    untidy: Option<io::Error>,
}

/// The plugin at its place, or what stands in its way there.
fn at_place(
    site: &Site,
    originals: &[Original],
    expected: Option<&str>,
) -> Result<Option<package::Installed>> {
    inspect_old(site, &site.target(), originals, expected).map_err(|e| {
        if misfit(&e) {
            fault(Cause::Foreign, e.to_string())
        } else {
            e
        }
    })
}

/// The last move of `swap` is the commit point: what it took out of `active` is gone from there, and a new plugin stands at
/// its place. One that somebody took out of `active` instead, a virus scanner for one, was never published.
fn committed(active: &Path, target: &Path, plan: &Plan) -> Result<bool> {
    if plan.edit {
        Ok(!exists(&active.join("replacement"))?)
    } else if plan.new.is_some() {
        Ok(!exists(&active.join("next"))? && exists(target)?)
    } else {
        exists(&active.join("previous"))
    }
}

/// Every step looks at what is there, so that a try after a wait goes on from it.
fn roll_back(site: &Site, active: &Path, plan: &Plan, event: &impl Fn(&str)) -> Result<()> {
    let target = site.target();
    let (old, new) = (active.join("previous"), active.join("next"));
    if plan.new.is_some() && !exists(&new)? && exists(&target)? {
        let live = inspect(site, &target)?.ok_or_else(|| bad("missing publication"))?;
        require(Some(live.mark) == plan.new, "unexpected publication")?;
        move_to(&target, &new, false)?;
        event("withdrew");
    }
    if exists(&old)? {
        let prior = inspect_old(site, &old, &[], plan.old.as_deref())?
            .ok_or_else(|| bad("missing previous"))?;
        require(
            Some(prior.mark) == plan.old && !exists(&target)?,
            "unexpected previous",
        )?;
        move_to(&old, &target, false)?;
        event("restored");
    }
    Ok(())
}

fn recover(site: &Site, event: &impl Fn(&str)) -> Result<Option<Recovered>> {
    let active = site.state.join("active");
    if !exists(&active)? {
        return Ok(None);
    }
    let mut wait = SwapWait::default();
    let mut done = false;
    let mut crossing = false;
    let mut set_aside = false;
    let mut look = || -> Result<Plan> {
        let _held = directory(&active)?;
        let plan = read_plan(site, &active)?;
        if plan.beside {
            crossing = true;
            (done, set_aside) = beside::settle(site, &plan, &mut wait, event)?;
            return Ok(plan);
        }
        done = committed(&active, &site.target(), &plan)?;
        if !done {
            wait.retry(|| roll_back(site, &active, &plan, event))?;
        }
        Ok(plan)
    };
    let (id, aside, uninstalled, changed) = match look() {
        Ok(plan) if done => (plan.id, false, plan.new.is_none(), plan.changed),
        Ok(plan) => (plan.id, set_aside, false, Vec::new()),
        Err(e) if crossing => return Err(e),
        // What is there now is not this step's to change. It would stop every later one if it stayed.
        Err(e) if misfit(&e) => {
            let id = match read_plan(site, &active) {
                Ok(plan) => plan.id,
                Err(_) => run_id()?,
            };
            (id, true, false, Vec::new())
        }
        Err(e) => return Err(e),
    };
    let (archive, untidy) = match archive(site, &id, done, &mut wait) {
        Err(e) if done => (active, Some(e)),
        moved => (moved?, None),
    };
    event("recovered");
    Ok(Some(Recovered {
        archive,
        aside,
        uninstalled,
        changed,
        untidy,
    }))
}

fn run_id() -> Result<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?;
    digest(format!("{}:{}", std::process::id(), now.as_nanos()).as_bytes())
}

fn fresh(site: &Site, beside: bool) -> Result<(String, PathBuf)> {
    let id = if beside {
        windows::random_id()?
    } else {
        run_id()?
    };
    let draft = site.state.join(format!("draft-{id}"));
    fs::create_dir(&draft)?;
    Ok((id, draft))
}

#[path = "setup.rs"]
pub(crate) mod setup;
use setup::{Change, Image, stage};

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

fn swap(
    site: &Site,
    plan: &Plan,
    edit: Option<&Edit>,
    event: &impl Fn(&str),
    wait: &mut SwapWait,
) -> Result<()> {
    let active = beside::place(site, plan);
    let _held = directory(&active)?;
    let target = site.target();
    wait.retry(|| {
        let live = at_place(site, &[], plan.old.as_deref())?;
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
            let staged = inspect_old(site, &next, &[], plan.new.as_deref())?
                .ok_or_else(|| bad("missing stage"))?;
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
    run_on(site, action, helper, originals, event, setup::across(site))
}

pub(super) fn run_on(
    site: &Site,
    action: Action<'_>,
    helper: Option<Helper>,
    originals: &[Original],
    event: impl Fn(&str),
    beside: bool,
) -> Result<Outcome> {
    let _pins = roots(site, beside)?;
    let mut out = Outcome::default();
    let result = work(site, action, helper, originals, &event, &mut out, beside);
    // Before the old copies join it, this names only what this run left behind.
    let left = out.kept.first().cloned();
    let newest = out.archive.as_ref().or(out.recovered.as_ref()).cloned();
    history::prune(site, newest.as_deref(), &mut out.kept);
    match (result, left) {
        (Ok(()), _) => Ok(out),
        (Err(e), Some(path)) => Err(named(&e, &path)),
        (Err(e), None) => Err(e),
    }
}

/// The failure, with the place of the step it left behind and of the old plugin in it.
fn named(e: &io::Error, path: &Path) -> io::Error {
    let text = format!("{e}; an earlier step is kept in {}", path.display());
    fault(cause(e), text)
}

fn work(
    site: &Site,
    action: Action<'_>,
    helper: Option<Helper>,
    originals: &[Original],
    event: &impl Fn(&str),
    out: &mut Outcome,
    beside: bool,
) -> Result<()> {
    let mut untidy = None;
    let mut uninstalled = false;
    if let Some(found) = recover(site, event)? {
        if found.aside || found.untidy.is_some() || !found.changed.is_empty() {
            out.kept.push(found.archive.clone());
        }
        out.recovered = Some(found.archive);
        out.changed = found.changed;
        (untidy, uninstalled) = (found.untidy, found.uninstalled);
    }
    let old = at_place(site, originals, None)?;
    if matches!(action, Action::Install { force: false, .. })
        && let Some(prior) = &old
        && !prior.changed.is_empty()
    {
        return Err(package::edited(&prior.changed));
    }
    let install = matches!(action, Action::Install { .. });
    if old.is_none() && !install {
        if uninstalled {
            out.archive.clone_from(&out.recovered);
        }
        return Ok(());
    }
    let (edit, group) = prepare(site, old.as_ref().map(|o| o.manifest.group), install)?;
    let incoming = match action {
        Action::Install { files, force } => {
            let Some(image) = Image::prepare(site, files, &old, group, force, edit.is_some())?
            else {
                return Ok(());
            };
            Some(image)
        }
        Action::Uninstall => None,
    };
    if let Some(e) = untidy {
        return Err(e);
    }
    Change {
        site,
        beside,
        old,
        incoming,
        scope: None,
        helper,
        edit,
    }
    .finish(out, event)
}

#[path = "finish.rs"]
mod finish;
