//! Read-only preflight for setup. An incomplete observation cannot clear the way.
use host_proc::{Id, SetupImage, Snapshot, rm};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Antigravity,
    Ours,
    Other,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::Ours => "ours",
            Self::Other => "other",
        }
    }
}

#[derive(Debug)]
pub struct Holder {
    pub id: Id,
    pub program: PathBuf,
    pub kind: Kind,
    /// Restart Manager found an open plugin file, even when this is
    /// one of the programs whose handover setup normally handles.
    pub held: bool,
}

impl Holder {
    pub fn blocks_plugin(&self) -> bool {
        self.held || self.kind != Kind::Ours
    }
}

fn key(p: &Path) -> PathBuf {
    PathBuf::from(p.as_os_str().to_string_lossy().to_uppercase())
}

fn legacy(args: &[String]) -> bool {
    let mut words = args.iter().skip(1);
    let mut take = |value: &str| words.next().is_some_and(|w| w.eq_ignore_ascii_case(value));
    take("-I")
        && take("-B")
        && match words.next() {
            Some(script) if script.eq_ignore_ascii_case("run_relay.py") => true,
            Some(flag) if flag.eq_ignore_ascii_case("-X") => {
                words
                    .next()
                    .is_some_and(|w| w.eq_ignore_ascii_case("disable-remote-debug"))
                    && words.next().is_some_and(|w| {
                        w.to_ascii_lowercase().ends_with(r"\mcp\run_mcp.py")
                            && w.len() > r"\mcp\run_mcp.py".len()
                    })
            }
            _ => false,
        }
}

struct Candidate {
    id: Id,
    program: PathBuf,
    parent: Option<Id>,
    args: Vec<String>,
    held: bool,
}

// Windows can report either spelling across the installer's runtime
// rename. The interpreter and relay arguments still have to agree.
fn relay_runtime(home: &Path, image: &Path) -> bool {
    let Some(parent) = image.parent() else {
        return false;
    };
    if image.file_name().is_none_or(|v| v != "PYTHONW.EXE") || parent.parent() != Some(home) {
        return false;
    }
    let Some(name) = parent.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name == "RUNTIME"
        || name.strip_prefix("RUNTIME.OLD-").is_some_and(|v| {
            let stamp = v.strip_suffix("-NEW").unwrap_or(v);
            stamp.len() == 14 && stamp.bytes().all(|c| c.is_ascii_digit())
        })
}

fn classify(home: &Path, plugin: &Path, rows: Vec<Candidate>) -> Vec<Holder> {
    let (home, plugin) = (key(home), key(plugin));
    let starter = plugin.join(r"MCP\RUN_MCP.EXE");
    let native = [
        starter.clone(),
        plugin.join(r"SIDECARS\RELAY\RELAY.EXE"),
        plugin.join(r"SCRIPTS\ON_STOP.EXE"),
    ];
    let mut spared = HashSet::new();
    let mut launchers = HashSet::new();
    let mut children = HashMap::<Id, Vec<Id>>::new();
    for row in &rows {
        let image = key(&row.program);
        if image == starter {
            launchers.insert(row.id);
        }
        if let Some(parent) = row.parent {
            children.entry(parent).or_default().push(row.id);
        }
        let name = image.file_name().and_then(|p| p.to_str());
        if (name == Some("ANTIGRAVITY-AUTO-RESUME-MCP.EXE") && image.starts_with(&home))
            || (matches!(name, Some("PYTHON.EXE" | "PYTHONW.EXE"))
                && (image.starts_with(home.join("RUNTIME"))
                    || image.starts_with(home.join("RUNTIMES")))
                && row
                    .args
                    .iter()
                    .any(|w| w.to_ascii_lowercase().contains("watcher-launcher.py")))
        {
            spared.insert(row.id);
        }
    }
    // Setup manages the old watcher and tool launcher trees separately.
    let mut todo: Vec<_> = spared.iter().copied().collect();
    while let Some(parent) = todo.pop() {
        for child in children.get(&parent).into_iter().flatten() {
            if spared.insert(*child) {
                todo.push(*child);
            }
        }
    }
    let mut found = Vec::new();
    for row in rows {
        let image = key(&row.program);
        let core = image == home.join(r"APP\BIN\ANTIGRAVITY-AUTO-RESUME.EXE")
            && row.parent.is_some_and(|id| launchers.contains(&id))
            && matches!(row.args.as_slice(), [_, cmd, flag, dir]
                if cmd == "mcp" && flag == "--home" && key(Path::new(dir)) == home);
        let kind = if native.contains(&image)
            || core
            || (relay_runtime(&home, &image) && legacy(&row.args))
        {
            Kind::Antigravity
        } else if image.starts_with(&home) {
            if !row.held && (spared.contains(&row.id) || row.id.pid == std::process::id()) {
                continue;
            }
            Kind::Ours
        } else if row.held || image.starts_with(&plugin) {
            Kind::Other
        } else {
            continue;
        };
        found.push(Holder {
            id: row.id,
            program: row.program,
            kind,
            held: row.held,
        });
    }
    found.sort_by_key(|v| v.id.pid);
    found
}

fn programs(home: &Path) -> Option<Vec<PathBuf>> {
    // Keep the legacy image in the snapshot filter even in the interval
    // between moving runtime aside and copying the incoming application.
    let mut list = vec![home.join(r"runtime\pythonw.exe")];
    for name in ["app", "runtime", "runtimes"] {
        list.extend(
            plug_inst::inventory(&home.join(name), 65536usize.checked_sub(list.len())?).ok()?,
        );
    }
    Some(list)
}

// Only Restart Manager can turn a filename match outside the installation
// into a confirmed holder. Its observations must never be discarded.
fn candidate(home: &Path, held: bool, image: SetupImage) -> Option<Option<PathBuf>> {
    match image {
        SetupImage::Readable(path) => Some(Some(path)),
        _ if held => None,
        SetupImage::Foreign | SetupImage::Gone => Some(None),
        SetupImage::Unreadable(name) => outside(home, name.as_deref()?)?.then_some(None),
    }
}

// A device path has no drive letter. Even on a different volume the same
// suffix could be ours, so only a different directory clears a candidate.
fn outside(home: &Path, name: &str) -> Option<bool> {
    let home = home.to_str()?;
    let home = home.strip_prefix(r"\\?\").unwrap_or(home);
    let (drive, folder) = home.split_at_checked(2)?;
    if !drive.ends_with(':')
        || !drive.as_bytes().first()?.is_ascii_alphabetic()
        || !folder.starts_with(['\\', '/'])
    {
        return None;
    }
    let name = name.strip_prefix(r"\Device\")?;
    let (_, tail) = name.split_once('\\')?;
    if name
        .split('\\')
        .any(|s| matches!(s, "" | "." | "..") || s.contains([':', '/', '\0']))
    {
        return None;
    }
    let folder = Path::new(folder);
    if folder
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    Some(!key(&Path::new(r"\").join(tail)).starts_with(key(folder)))
}

/// Supply the resolved installation and the final plugin directory. None means
/// setup must wait for a complete inventory. No command line leaves this call.
/// An empty list is no promise that the folder can be renamed: a program that only stands in it (its working folder) holds
/// it too and is not seen here, so setup still has to take a refused move for "in use".
pub fn holders(home: &Path, plugin: &Path) -> Option<Vec<Holder>> {
    let files = plug_inst::inventory(plugin, 4096).ok()?;
    let programs = programs(home)?;
    let names = files
        .iter()
        .chain(
            programs
                .iter()
                .filter(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("exe"))),
        )
        .filter_map(|p| Some(p.file_name()?.to_str()?.to_uppercase()))
        .collect();
    let paths: Vec<_> = files.iter().map(PathBuf::as_path).collect();
    let held: HashSet<_> = rm::holders(&paths)?
        .into_iter()
        .map(|(pid, created)| Id { pid, created })
        .collect();
    let (snapshot, candidates) = Snapshot::matching(&names)?;
    let mut ids: HashSet<_> = candidates.into_iter().collect();
    ids.extend(&held);
    let mut rows = Vec::new();
    for &id in &ids {
        let named = held.contains(&id);
        let observed = if named {
            SetupImage::Readable(snapshot.image(id)?)
        } else {
            snapshot.setup_image(id)
        };
        let Some(program) = candidate(home, named, observed)? else {
            continue;
        };
        let image = key(&program);

        let args = if image.starts_with(key(home)) {
            match snapshot.details(id) {
                Some(details) => details.arguments,
                None if !named && matches!(snapshot.setup_image(id), SetupImage::Gone) => continue,
                None => return None,
            }
        } else {
            Vec::new()
        };
        // Follow intervening programs outside the installation too. Each
        // link must predate its child in the same Windows session.
        let mut parent = snapshot.parent(id);
        while let Some(p) = parent {
            if ids.contains(&p) {
                break;
            }
            parent = snapshot.parent(p);
        }
        rows.push(Candidate {
            id,
            program,
            args,
            parent: if image == key(&home.join(r"app\bin\antigravity-auto-resume.exe")) {
                snapshot.parent(id)
            } else {
                parent
            },
            held: named,
        });
    }
    Some(classify(home, plugin, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_unconfirmed_matches_may_be_skipped() {
        let home = Path::new(r"D:\Example");
        for image in [SetupImage::Gone, SetupImage::Foreign] {
            assert_eq!(candidate(home, false, image), Some(None));
        }
        for image in [
            SetupImage::Gone,
            SetupImage::Foreign,
            SetupImage::Unreadable(Some(r"\Device\HarddiskVolume2\Other\python.exe".into())),
        ] {
            assert_eq!(candidate(home, true, image), None);
        }
        assert_eq!(candidate(home, false, SetupImage::Unreadable(None)), None);
    }

    #[test]
    fn native_volume_is_only_evidence_against_a_match() {
        let home = Path::new(r"D:\Example");
        let check = |name: &str| candidate(home, false, SetupImage::Unreadable(Some(name.into())));
        assert_eq!(
            check(r"\Device\HarddiskVolume7\Example2\python.exe"),
            Some(None)
        );
        assert_eq!(
            check(r"\Device\HarddiskVolume7\eXamPle\runtime\python.exe"),
            None
        );
        for bad in [
            "",
            "python.exe",
            r"\Device\Disk",
            r"\Device\..\other.exe",
            r"\Device\Disk\..\other.exe",
        ] {
            assert_eq!(check(bad), None);
        }
    }

    #[test]
    fn native_and_legacy_installation_holders() {
        let home = Path::new(r"D:\Example");
        let plugin = Path::new(r"D:\plugins\antigravity-auto-resume");
        let id = |pid| Id {
            pid,
            created: u64::from(pid),
        };
        let row = |pid, path: PathBuf, words: &str, parent| Candidate {
            id: id(pid),
            program: path,
            parent: Some(id(parent)),
            args: words.split_whitespace().map(String::from).collect(),
            held: false,
        };
        let python = home.join(r"runtime\pythonw.exe");
        let core = home.join(r"app\bin\antigravity-auto-resume.exe");
        let mut foreign = row(10, PathBuf::from(r"D:\Example2\test.exe"), "", 0);
        foreign.held = true;
        let mut ours = row(14, core.clone(), "", 0);
        ours.held = true;
        let found = classify(
            home,
            plugin,
            vec![
                row(1, plugin.join(r"mcp\run_mcp.exe"), "", 0),
                row(2, core.clone(), r"core mcp --home D:\Example", 1),
                row(3, core, r"core mcp --home D:\Example", 0),
                row(4, python.clone(), "py -I -B run_relay.py", 0),
                row(
                    5,
                    python.clone(),
                    r"py -I -B -X disable-remote-debug D:\test\mcp\run_mcp.py",
                    0,
                ),
                row(6, python.clone(), "py -I -B run_relay.py.txt", 0),
                row(7, python.clone(), "py watcher-launcher.py", 0),
                row(8, python.clone(), "py", 7),
                row(9, PathBuf::from(r"D:\Example2\test.exe"), "", 0),
                foreign,
                ours,
                row(11, plugin.join(r"scripts\on_stop.exe"), "", 0),
                row(12, plugin.join(r"sidecars\relay\relay.exe"), "", 0),
                row(13, plugin.join("mine.exe"), "", 0),
            ],
        );
        let spared: Vec<_> = found
            .iter()
            .filter(|h| !h.blocks_plugin())
            .map(|h| h.id.pid)
            .collect();
        assert_eq!(spared, [3, 6]);
        let labels: Vec<_> = found.iter().map(|r| (r.id.pid, r.kind.word())).collect();
        assert_eq!(
            labels,
            [
                (1, "antigravity"),
                (2, "antigravity"),
                (3, "ours"),
                (4, "antigravity"),
                (5, "antigravity"),
                (6, "ours"),
                (10, "other"),
                (11, "antigravity"),
                (12, "antigravity"),
                (13, "other"),
                (14, "ours")
            ]
        );
    }

    #[test]
    fn program_inventory_ignores_unrelated_trees() {
        let home = std::env::temp_dir().join(format!("holder-test-{}", std::process::id()));
        let mut deep = home.join("logs");
        for _ in 0..50 {
            deep.push("d");
        }
        std::fs::create_dir_all(deep).unwrap();
        let app = home.join(r"app\bin");
        std::fs::create_dir_all(&app).unwrap();
        let core = app.join("core.exe");
        std::fs::write(&core, b"test").unwrap();
        let list = programs(&home).unwrap();
        assert!(list.contains(&core));
        assert!(list.contains(&home.join(r"runtime\pythonw.exe")));
    }

    #[test]
    fn renamed_runtime_still_belongs_to_the_plugin() {
        let home = Path::new(r"D:\Example");
        for dir in [
            "runtime.old-20261231010203",
            "runtime.old-20261231010203-new",
        ] {
            let found = classify(
                home,
                Path::new(r"D:\plugin"),
                vec![Candidate {
                    id: Id {
                        pid: 42,
                        created: 1,
                    },
                    program: home.join(dir).join("pythonw.exe"),
                    parent: None,
                    args: ["pythonw", "-I", "-B", "run_relay.py"]
                        .map(String::from)
                        .to_vec(),
                    held: false,
                }],
            );
            assert_eq!(found[0].kind, Kind::Antigravity);
        }
    }

    #[test]
    fn an_incomplete_inventory_is_unknown() {
        assert!(holders(Path::new("relative"), Path::new("relative")).is_none());
    }
}
