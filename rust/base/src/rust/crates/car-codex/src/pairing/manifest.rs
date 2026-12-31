//! Resolve a Store application's executable once per version. The process
//! family alone also names every helper and the package's bundled engines.
use super::*;
use crate::system::PackageRecord;
use car_platform::paths::normcase;
use std::io::Read;
use std::sync::Arc;

const MAX_BYTES: u64 = 1024 * 1024;

fn relative(path: &str) -> bool {
    path.len() <= 32767
        && path.to_ascii_lowercase().ends_with(".exe")
        && !path.contains([':', '/', '\0'])
        && path
            .split('\\')
            .all(|part| !part.is_empty() && !part.ends_with(['.', ' ']))
}

/// Use the resolved package folder, including a Store move to another
/// drive. Neither a manifest nor an image may redirect outside that folder.
fn read_entry(system: &dyn System, root: &str) -> Option<String> {
    let file = winpath::join(root, "AppxManifest.xml");
    if normcase(&system.resolve(&file)?) != normcase(&file) {
        return None;
    }
    let mut xml = String::new();
    system
        .open_manifest(&file)
        .ok()?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut xml)
        .ok()?;
    if xml.len() > MAX_BYTES as usize {
        return None;
    }
    let path =
        car_platform::appxstatus::application_executable(xml.trim_start_matches('\u{feff}'))?;
    if !relative(&path) {
        return None;
    }
    let image = winpath::join(root, &path);
    let resolved = system.resolve(&image)?;
    (inside(&resolved, root) && normcase(&resolved) == normcase(&image)).then_some(resolved)
}

/// Successful entries are immutable. Keep them across registration
/// refreshes, including the independent signer check.
static IMAGES: Mutex<Vec<Arc<Package>>> = Mutex::new(Vec::new());

struct Package {
    root: String,
    image: Option<String>,
    retry: Retry,
}

#[derive(Clone, Copy, Default)]
struct Retry {
    at: f64,
    delay: f64,
}

impl Retry {
    fn waiting(self, now: f64) -> bool {
        (0.0..self.delay).contains(&(now - self.at))
    }

    fn next(self, now: f64) -> Self {
        Self {
            at: now,
            delay: (self.delay * 2.0).clamp(INVENTORY_SECONDS, 600.0),
        }
    }
}

fn package(system: &dyn System, root: &str) -> Arc<Package> {
    let mut images = IMAGES.lock().unwrap_or_else(|p| p.into_inner());
    let now = system.monotonic();
    let mut retry = Retry::default();
    if let Some(i) = images
        .iter()
        .position(|p| p.root.eq_ignore_ascii_case(root))
    {
        let old = &images[i];
        if old.image.is_some() || old.retry.waiting(now) {
            return Arc::clone(old);
        }
        retry = images.remove(i).retry;
    }
    if images.len() >= MAINS_KEPT {
        images.remove(0);
    }
    let answer = Arc::new(Package {
        root: root.into(),
        image: read_entry(system, root),
        retry: retry.next(now),
    });
    images.push(Arc::clone(&answer));
    answer
}

pub(super) fn entry(system: &dyn System, root: &str) -> Option<String> {
    package(system, root).image.clone()
}

fn installed(system: &dyn System, record: PackageRecord) -> Option<Arc<Package>> {
    if !record.from_store || record.name != CODEX_APP_NAME || record.root.is_empty() {
        return None;
    }
    let root = system.resolve(&record.root)?;
    let name = points(&crate::paths::name_of(&root));
    let at = refold::literal(&name, 0, "OpenAI.Codex_")?;
    if !ends_with_publisher(&name[at..]) {
        return None;
    }
    Some(package(system, &root))
}

struct Lookup {
    at: f64,
    reported: bool,
    packages: Vec<Arc<Package>>,
    misses: Vec<(String, Retry)>,
}

impl Lookup {
    fn knows(&self, path: &str) -> bool {
        self.packages
            .iter()
            .any(|pkg| pkg.image.is_some() && inside(path, &pkg.root))
    }
}

static CACHE: Mutex<Option<Arc<Lookup>>> = Mutex::new(None);

pub(super) fn forget() {
    *CACHE.lock().unwrap_or_else(|p| p.into_inner()) = None;
    IMAGES.lock().unwrap_or_else(|p| p.into_inner()).clear();
}

fn package_folder(path: &str) -> &str {
    for (end, _) in path.match_indices('\\') {
        let parent = &path[..end];
        if let Some((_, name)) = parent.rsplit_once('\\')
            && name
                .get(..13)
                .is_some_and(|s| s.eq_ignore_ascii_case("OpenAI.Codex_"))
        {
            return parent;
        }
    }
    path
}

/// An inventory expires after seconds. The Store changes the directory
/// name on update, so only an unknown folder or failed read needs a retry
/// before the hourly refresh. Never schedule a wake for either.
fn lookup(system: &dyn System, path: &str) -> Arc<Lookup> {
    let now = system.monotonic();
    let mut cache = CACHE.lock().unwrap_or_else(|p| p.into_inner());
    let mut retry = Retry::default();
    if let Some(held) = cache.as_ref() {
        let age = now - held.at;
        if (0.0..3600.0).contains(&age) && (age < INVENTORY_SECONDS || held.knows(path)) {
            return Arc::clone(held);
        }
        if let Some((_, miss)) = held.misses.iter().find(|(root, _)| inside(path, root)) {
            if miss.waiting(now) {
                return Arc::clone(held);
            }
            retry = *miss;
        }
    }
    let records = system.package_records(&codex_app_family());
    let reported = records.is_ok();
    let records = records.unwrap_or_default();
    let packages = if records.len() <= MAINS_KEPT {
        records
            .into_iter()
            .filter_map(|record| installed(system, record))
            .collect()
    } else {
        Vec::new()
    };
    let mut answer = Lookup {
        at: now,
        reported,
        packages,
        misses: cache
            .as_ref()
            .map(|old| old.misses.clone())
            .unwrap_or_default(),
    };
    answer.misses.retain(|(root, _)| {
        !inside(path, root)
            && !answer
                .packages
                .iter()
                .any(|p| p.image.is_some() && p.root.eq_ignore_ascii_case(root))
    });
    if !answer.knows(path) {
        if answer.misses.len() >= MAINS_KEPT {
            answer.misses.remove(0);
        }
        answer
            .misses
            .push((package_folder(path).to_owned(), retry.next(now)));
    }
    let answer = Arc::new(answer);
    *cache = Some(Arc::clone(&answer));
    answer
}

/// Without package information retain only the pre-existing path rules.
/// A reported installation never vouches for another folder beside it.
pub(super) fn main(system: &dyn System, path: &str) -> Option<bool> {
    let known = lookup(system, path);
    if !known.reported {
        return None;
    }
    Some(known.packages.iter().any(|pkg| {
        inside(path, &pkg.root)
            && match &pkg.image {
                Some(image) => normcase(path) == normcase(image),
                None => package_app(system, path),
            }
    }))
}

pub(super) fn named_main(system: &dyn System, path: &str) -> bool {
    !resource(path)
        && (main_slot(system, path)
            || (package_file(system, path) && main(system, path) == Some(true)))
}

/// Only folders inside the package count. Its parent drive can itself
/// contain a folder called resources.
pub(super) fn resource(path: &str) -> bool {
    for part in path.rsplit('\\').skip(1) {
        if part.eq_ignore_ascii_case("resources") {
            return true;
        }
        if part.eq_ignore_ascii_case("WindowsApps") {
            break;
        }
    }
    false
}

/// The ordinary pair proves its layout without an installation lookup.
/// Check all independent candidates before taking that shortcut.
pub(super) fn select(system: &dyn System, rows: &[Value], mains: &mut Vec<&Value>) {
    if let [one] = mains.as_slice()
        && let Some(app) = pyval::text(field(one, "path"))
        && package_app(system, app)
        && let Some((folder, _)) = app.rsplit_once('\\')
        && rows.iter().any(|row| {
            pyval::text(field(row, "path")).is_some_and(|path| {
                path.get(..folder.len())
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(folder))
                    && path[folder.len()..]
                        .get(..r"\resources\".len())
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(r"\resources\"))
                    && path
                        .rsplit('\\')
                        .next()
                        .is_some_and(|name| name.eq_ignore_ascii_case("codex.exe"))
            })
        })
    {
        // A previously read manifest can contradict the historical name.
        if let Some(known) = CACHE.lock().unwrap_or_else(|p| p.into_inner()).as_ref()
            && known.packages.iter().any(|pkg| {
                inside(app, &pkg.root)
                    && pkg
                        .image
                        .as_ref()
                        .is_some_and(|image| normcase(app) != normcase(image))
            })
        {
            mains.clear();
        }
        return;
    }
    mains.retain(|row| main_place(system, &path_text(row).unwrap_or_default()));
}

/// The registered application, or the historical places when the
/// inventory predates package information.
pub fn main_place(system: &dyn System, path: &str) -> bool {
    if resource(path) || !package_file(system, path) {
        return false;
    }
    main(system, path).unwrap_or_else(|| historical(system, path))
}

/// Directly in the package's `app` folder or in its own.
fn historical(system: &dyn System, path: &str) -> bool {
    main_slot(system, path)
        || package_parts(system, &points(path))
            .is_some_and(|(_, rest)| components(rest).is_some_and(|parts| parts.len() == 1))
}

/// No engine is taken from a place the main may be in: the registered application's or, where no manifest names one,
/// every historical place.
pub(super) fn may_be_main(system: &dyn System, path: &str) -> bool {
    main_place(system, path) || (!lookup(system, path).knows(path) && historical(system, path))
}
