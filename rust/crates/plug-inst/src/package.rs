use super::*;
use disk::{LIMIT, TOTAL, directory, exists, read};
use windows::digest;

pub const MARK: &str = ".resume-owner";
const INDEX: &str = ".resume-files.json";
type Files = BTreeMap<String, String>;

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
        for path in spec.required {
            get(path)?;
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
        if prefix.is_empty() && matches!(name.as_str(), MARK | INDEX) {
            continue;
        }
        let key = format!("{prefix}{name}");
        disk::relative(&key)?;
        let p = item.path();
        require(exists(&p)?, "file vanished")?;
        if item.file_type()?.is_dir() {
            let _dir = directory(&p)?;
            scan(&p, &format!("{key}/"), found, left, entries)?;
        } else {
            let data = read(&p, *left)?;
            *left = left.saturating_sub(data.len());
            found.insert(key, digest(&data)?);
        }
    }
    Ok(())
}

pub fn inspect(site: &Site, path: &Path) -> Result<Option<Installed>> {
    if !exists(path)? {
        return Ok(None);
    }
    let _dir = directory(path)?;
    let owner = path.join(MARK);
    require(exists(&owner)?, "foreign plugin folder")?;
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
    let mut found = Files::new();
    let mut left = TOTAL;
    let mut entries = 4096;
    scan(path, "", &mut found, &mut left, &mut entries)?;
    let mut changed = vec![];
    for (name, hash) in &m.files {
        if found.remove(name).as_ref() != Some(hash) {
            changed.push(name.clone());
        }
    }
    changed.extend(found.into_keys());
    Ok(Some(Installed {
        manifest: m,
        changed,
        mark,
    }))
}
