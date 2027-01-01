use super::*;
use disk::{LIMIT, TOTAL, directory, exists, read};
use windows::digest;

pub const MARK: &str = ".resume-owner";
pub(crate) const INDEX: &str = ".resume-files.json";
type Files = Original;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    owner: String,
    target: PathBuf,
    pub version: String,
    pub files: Files,
    pub group: bool,
}

pub struct Installed {
    pub manifest: Manifest,
    pub changed: Vec<String>,
    pub mark: String,
}

fn number(s: &str) -> Result<u32> {
    require(
        s.len() <= 6 && s.bytes().all(|c| c.is_ascii_digit()),
        "bad version",
    )?;
    s.parse().map_err(|_| bad("bad number"))
}

pub fn version(s: &str) -> Result<(u32, u32, u32, u8, u32)> {
    let (base, stage) = s.split_once('-').map_or((s, None), |(a, b)| (a, Some(b)));
    let mut parts = base.split('.');
    let mut next = || number(parts.next().ok_or_else(|| bad("short version"))?);
    let (a, b, c) = (next()?, next()?, next()?);
    require(parts.next().is_none(), "long version")?;
    let Some(stage) = stage else {
        return Ok((a, b, c, 2, 1));
    };
    let (kind, n) = if let Some((kind, n)) = stage.split_once('.') {
        let num = number(n)?;
        require(
            (2..=999).contains(&num) && !n.starts_with('0'),
            "bad prerelease",
        )?;
        (kind, num)
    } else {
        (stage, 1)
    };
    require(matches!(kind, "alpha" | "beta"), "unknown release")?;
    Ok((a, b, c, u8::from(kind == "beta"), n))
}

impl Manifest {
    pub fn new(site: &Site, files: &Payload, group: bool) -> Result<Self> {
        let spec = site.product.spec();
        require(files.len() <= 512, "too many files")?;
        let mut left = TOTAL;
        let mut index = Files::new();
        for (path, data) in files {
            disk::relative(path)?;
            left = left
                .checked_sub(data.len())
                .ok_or_else(|| bad("payload limit"))?;
            index.insert(path.clone(), digest(data)?);
        }
        let get = |name: &str| {
            files
                .get(name)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| bad("missing required file"))
        };
        // Keep accepting a complete Python payload, never a mixture
        // standing in for a missing native program.
        let python = matches!(site.product, Product::Antigravity)
            && !spec
                .required
                .iter()
                .any(|p| p.ends_with(".exe") && files.contains_key(*p));
        for path in spec.required {
            get(match (*path, python) {
                ("scripts/on_stop.exe", true) => "scripts/on_stop.py",
                ("sidecars/relay/relay.exe", true) => "sidecars/relay/run_relay.py",
                ("mcp/run_mcp.exe", true) => "mcp/run_mcp.py",
                _ => path,
            })?;
        }
        let row = settings::object(get(spec.descriptor)?)?;
        require(
            row.get("name").and_then(|v| v.as_str()) == Some(spec.id),
            "wrong plugin",
        )?;
        let v = row
            .get("version")
            .and_then(|v| v.as_str())
            .ok_or_else(|| bad("version"))?;
        version(v)?;
        if matches!(site.product, Product::Antigravity) {
            const ADVANCED_SKILL: &str = "skills/antigravity-auto-resume-advanced/SKILL.md";
            if let Some(edition) = settings::object(get("sidecars/relay/sidecar.json")?)
                .ok()
                .and_then(|sidecar| {
                    sidecar
                        .get("env")?
                        .get("ANTIGRAVITY_AUTO_RESUME_RELAY_EDITION")?
                        .as_str()
                        .map(str::to_owned)
                })
            {
                match edition.as_str() {
                    "advanced" => {
                        get(ADVANCED_SKILL)?;
                    }
                    "standard" => {
                        require(
                            !files.contains_key(ADVANCED_SKILL),
                            "standard plugin holds advanced skill",
                        )?;
                    }
                    _ => return Err(bad("unknown plugin edition")),
                }
            }
        }
        #[cfg(not(aar_standard_release))]
        if let Some((file, market)) = spec.market {
            let m = settings::object(get(file)?)?;
            let entries = m
                .get("plugins")
                .and_then(|v| v.as_array())
                .ok_or_else(|| bad("marketplace plugins"))?;
            let [entry] = entries.as_slice() else {
                return Err(bad("expected one plugin"));
            };
            let source = entry.get("source").ok_or_else(|| bad("missing source"))?;
            let local = match site.product {
                Product::Claude => source == "./plugins/auto-resume-relay",
                Product::Codex => {
                    source.get("source").is_some_and(|s| s == "local")
                        && source.get("path").is_some_and(|s| s == "./")
                }
                _ => false,
            };
            require(
                local
                    && m.get("name").is_some_and(|n| n == market)
                    && entry.get("name").is_some_and(|n| n == spec.id),
                "wrong marketplace",
            )?;
        }
        Ok(Self {
            owner: spec.id.into(),
            target: site.target(),
            version: v.into(),
            files: index,
            group,
        })
    }

    pub fn stamp(&self) -> Result<String> {
        Ok(format!(
            "resume-v1 {} {}",
            self.owner,
            digest(&encode(self)?)?
        ))
    }

    pub fn publish_metadata(&self, folder: &Path) -> Result<()> {
        let data = encode(self)?;
        require(data.len() <= LIMIT, "index size")?;
        disk::write(&folder.join(INDEX), &data)?;
        disk::write(&folder.join(MARK), self.stamp()?.as_bytes())
    }
}

fn scan(
    folder: &Path,
    prefix: &str,
    found: &mut Files,
    left: &mut usize,
    entries: &mut usize,
) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        *entries = entries.checked_sub(1).ok_or_else(|| bad("tree size"))?;
        let item = entry?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| bad("file name"))?;
        let key = format!("{prefix}{name}");
        disk::relative(&key)?;
        let p = item.path();
        require(exists(&p)?, "file vanished")?;
        if item.file_type()?.is_dir() {
            let _dir = directory(&p)?;
            let count = found.len();
            scan(&p, &format!("{key}/"), found, left, entries)?;
            if found.len() == count {
                // A release made from a file list never creates an empty directory.
                found.insert(format!("{key}/"), String::new());
            }
        } else {
            let data = read(&p, *left)?;
            *left = left.saturating_sub(data.len());
            found.insert(key, digest(&data)?);
        }
    }
    Ok(())
}

fn differences(expected: &Files, found: &Files) -> Vec<String> {
    expected
        .keys()
        .filter(|k| expected.get(*k) != found.get(*k))
        .chain(found.keys().filter(|k| {
            !expected.contains_key(*k)
                && !(k.ends_with('/') && expected.keys().any(|name| name.starts_with(*k)))
        }))
        .cloned()
        .collect()
}

pub fn edited(names: &[String]) -> io::Error {
    fault(
        Cause::Foreign,
        format!("plugin differs: {}", names.join(", ")),
    )
}

pub fn inspect(site: &Site, path: &Path) -> Result<Option<Installed>> {
    inspect_old(site, path, &[], None)
}

/// Only admission uses the caller's release catalogue. After a crash the plan
/// binds the previous tree to its exact bytes even without that catalogue.
pub fn inspect_old(
    site: &Site,
    path: &Path,
    originals: &[Original],
    expected: Option<&str>,
) -> Result<Option<Installed>> {
    if !exists(path)? {
        return Ok(None);
    }
    let _dir = directory(path)?;
    if expected.is_some_and(|v| v.starts_with("edited-v1 ")) {
        return removal_snapshot(site, path).map(Some);
    }
    let owner = path.join(MARK);
    let marked = exists(&owner)?;
    if !marked {
        require(
            matches!(site.product, Product::Antigravity)
                && (!originals.is_empty() || expected.is_some_and(|v| v.starts_with("python-v1 "))),
            "foreign plugin folder",
        )?;
    }
    let mut found = Files::new();
    let mut left = if marked {
        TOTAL.saturating_add(LIMIT).saturating_add(256)
    } else {
        TOTAL
    };
    scan(path, "", &mut found, &mut left, &mut 4096)?;
    if !marked {
        return python(site, path, found, originals, expected).map(Some);
    }
    let mark = String::from_utf8(read(&owner, 256)?).map_err(|_| bad("ownership mark"))?;
    let bytes = read(&path.join(INDEX), LIMIT)?;
    let m: Manifest = decode(&bytes)?;
    require(
        m.owner == site.product.spec().id
            && m.target == site.target()
            && encode(&m)? == bytes
            && m.stamp()? == mark,
        "invalid ownership",
    )?;
    version(&m.version)?;
    found.remove(INDEX);
    found.remove(MARK);
    let changed = differences(&m.files, &found);
    Ok(Some(Installed {
        manifest: m,
        changed,
        mark,
    }))
}

fn python(
    site: &Site,
    path: &Path,
    found: Files,
    originals: &[Original],
    expected: Option<&str>,
) -> Result<Installed> {
    if expected.is_none() {
        let closest = originals
            .iter()
            .map(|release| differences(release, &found))
            .min_by_key(Vec::len)
            .ok_or_else(|| bad("no published release"))?;
        if !closest.is_empty() {
            return Err(edited(&closest));
        }
    }
    // Which releases there are and which files each had is the catalogue's to say. The first ones had fewer
    // than a payload needs today.
    let spec = site.product.spec();
    require(
        !found.contains_key(INDEX) && !found.contains_key(MARK) && found.len() <= 512,
        "not a published release",
    )?;
    let descriptor = read(&path.join(spec.descriptor), LIMIT)?;
    require(
        found.get(spec.descriptor) == Some(&digest(&descriptor)?),
        "plugin.json changed",
    )?;
    let row = settings::object(
        descriptor
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(&descriptor),
    )?;
    require(
        row.get("name").is_some_and(|v| v == spec.id),
        "unknown plugin.json",
    )?;
    let release = row
        .get("version")
        .and_then(|v| v.as_str())
        .ok_or_else(|| bad("plugin.json version"))?;
    version(release)?;
    let manifest = Manifest {
        owner: spec.id.into(),
        target: site.target(),
        version: release.into(),
        files: found,
        group: false,
    };
    let mark = format!("python-v1 {}", digest(&encode(&manifest)?)?);
    require(
        expected.is_none_or(|v| v == mark),
        "previous plugin changed",
    )?;
    Ok(Installed {
        manifest,
        changed: Vec::new(),
        mark,
    })
}

/// Removal can take a changed tree away whole. Bind even the private
/// index and stamp to the review so no later change can ride along.
pub(crate) fn removal_snapshot(site: &Site, path: &Path) -> Result<Installed> {
    require(
        matches!(site.product, Product::Antigravity),
        "wrong product",
    )?;
    let _pin = directory(path)?;
    let mut files = Files::new();
    let mut left = TOTAL.saturating_add(LIMIT).saturating_add(256);
    scan(path, "", &mut files, &mut left, &mut 4096)?;
    let spec = site.product.spec();
    let descriptor = read(&path.join(spec.descriptor), LIMIT)?;
    let row = settings::object(
        descriptor
            .strip_prefix(b"\xef\xbb\xbf")
            .unwrap_or(&descriptor),
    )?;
    require(
        row.get("name").is_some_and(|v| v == spec.id)
            && files.get(spec.descriptor) == Some(&digest(&descriptor)?),
        "wrong plugin",
    )?;
    let manifest = Manifest {
        owner: spec.id.into(),
        target: site.target(),
        files,
        group: false,
        version: row
            .get("version")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .into(),
    };
    Ok(Installed {
        mark: format!("edited-v1 {}", digest(&encode(&manifest)?)?),
        // The whole tree is private. No original file list is trusted.
        changed: vec![".".into()],
        manifest,
    })
}
