//! Files trusted by plug-inst. The two homes are the resolved product
//! folder and the final plugin folder, never the staging directory.
use super::{EDITION, RELAY_HOME, local, published, win};
use plug_inst::{Original, Payload};
use serde_json::Value;
use std::{fmt::Write, path::Path};

macro_rules! template {
    ($name:literal) => {
        include_bytes!(concat!("../../../../antigravity-plugin/", $name))
    };
}
const MANIFEST: &[u8] = template!("plugin.json");
pub const PLUGIN_NAME: &str = "antigravity-auto-resume";
pub const PLUGIN_SKILL: &str = "skills/antigravity-auto-resume/SKILL.md";
pub const ADVANCED_PLUGIN_SKILL: &str = "skills/antigravity-auto-resume-advanced/SKILL.md";
const RELAY: &str = "sidecars/relay/relay.exe";
const MCP: &str = "mcp/run_mcp.exe";
const STOP: &str = "scripts/on_stop.exe";
/// The tools' server in the template.
const SERVER: &str = "resume";

const STANDARD_FILES: [&str; 8] = [
    "plugin.json",
    "hooks.json",
    "scripts/on_stop.py",
    "sidecars/relay/sidecar.json",
    "sidecars/relay/run_relay.py",
    "mcp_config.json",
    "mcp/run_mcp.py",
    PLUGIN_SKILL,
];

const ADVANCED_FILES: [&str; 9] = [
    "plugin.json",
    "hooks.json",
    "scripts/on_stop.py",
    "sidecars/relay/sidecar.json",
    "sidecars/relay/run_relay.py",
    "mcp_config.json",
    "mcp/run_mcp.py",
    PLUGIN_SKILL,
    ADVANCED_PLUGIN_SKILL,
];

/// Relative file paths published for one edition (`scripts/plugin_setup.py:plugin_files`).
/// The advanced skill ships only with `Edition::Advanced` and never with `Edition::Standard`.
pub fn plugin_files(edition: Edition) -> &'static [&'static str] {
    match edition {
        Edition::Standard => &STANDARD_FILES,
        Edition::Advanced => &ADVANCED_FILES,
    }
}

pub(crate) fn version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        serde_json::from_slice::<Value>(MANIFEST)
            .ok()
            .and_then(|row| Some(row.get("version")?.as_str()?.to_owned()))
            .unwrap_or_else(|| "unknown".to_owned())
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Standard,
    Advanced,
}

/// The Python installer's json.dumps(indent=2, ensure_ascii=True) on Windows.
fn document(value: Value) -> Option<Vec<u8>> {
    let mut out = String::new();
    for unit in serde_json::to_string_pretty(&value).ok()?.encode_utf16() {
        match unit {
            10 => out.push_str("\r\n"),
            0..=126 => out.push(char::from(u8::try_from(unit).ok()?)),
            _ => write!(out, "\\u{unit:04x}").ok()?,
        }
    }
    out.push_str("\r\n");
    Some(out.into_bytes())
}

fn path(p: &Path) -> Option<String> {
    let text = p.to_str()?;
    if !local(p)
        || text.contains(['%', '!', '"', '\r', '\n', '\0'])
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return None;
    }
    Some(text.replace('/', "\\"))
}

/// The manifest as the edition's archive carries it: the release writes the edition into the name Antigravity shows.
fn manifest(edition: Edition) -> Option<Vec<u8>> {
    if edition == Edition::Standard {
        return Some(MANIFEST.to_vec());
    }
    let mut row: Value = serde_json::from_slice(MANIFEST).ok()?;
    let name = row.get_mut("displayName")?;
    *name = format!("{} Advanced", name.as_str()?).into();
    document(row)
}

/// The files that name this installation. `server` is the name of the tools' server, and none where the plugin had none.
fn documents(
    home: &Path,
    target: &Path,
    edition: Edition,
    native: bool,
    server: Option<&str>,
) -> Option<Payload> {
    let product = path(home)?;
    path(target)?;
    let python = path(&home.join("runtime/pythonw.exe"))?;
    let source = path(&home.join("app/src"))?;
    let script = path(&target.join("scripts/on_stop.py"))?;
    let mcp = path(&target.join("mcp/run_mcp.py"))?;
    let mut side: Value = serde_json::from_slice(template!("sidecars/relay/sidecar.json")).ok()?;
    let mut hooks: Value = serde_json::from_slice(template!("hooks.json")).ok()?;
    let (program, args, hook) = if native {
        let stop = path(&target.join(STOP))?;
        (
            path(&target.join(RELAY))?,
            vec![source.clone()],
            format!(r#""{stop}" "{source}" "{product}""#),
        )
    } else {
        (
            python.clone(),
            vec![
                "-I".into(),
                "-B".into(),
                "run_relay.py".into(),
                source.clone(),
            ],
            format!(r#""{python}" -I -B "{script}" "{source}" "{product}""#),
        )
    };
    *side.get_mut("command")? = program.into();
    *side.get_mut("args")? = args.into();
    let env = side.get_mut("env")?.as_object_mut()?;
    env.insert(RELAY_HOME.into(), product.clone().into());
    let edition = match edition {
        Edition::Standard => "standard",
        Edition::Advanced => "advanced",
    };
    env.insert(EDITION.into(), edition.into());
    *hooks.pointer_mut("/antigravity-auto-resume-passive-stop/Stop/0/command")? = hook.into();
    let mut files = Payload::new();
    files.insert("sidecars/relay/sidecar.json".into(), document(side)?);
    files.insert("hooks.json".into(), document(hooks)?);
    let Some(name) = server else {
        return Some(files);
    };
    let mut servers: Value = serde_json::from_slice(template!("mcp_config.json")).ok()?;
    let all = servers.get_mut("mcpServers")?.as_object_mut()?;
    let mut server = all.remove(SERVER)?;
    if native {
        *server.get_mut("command")? = path(&target.join(MCP))?.into();
        *server.get_mut("args")? = vec![product.clone()].into();
    } else {
        *server.get_mut("command")? = python.into();

        for word in server.get_mut("args")?.as_array_mut()? {
            *word = match word.as_str()? {
                "@APP_SRC@" => source.clone(),
                "@RUN_MCP@" => mcp.clone(),
                "@PRODUCT_HOME@" => product.clone(),
                _ => continue,
            }
            .into();
        }
    }
    *server.get_mut("cwd")? = product.into();
    all.insert(name.to_owned(), server);
    files.insert("mcp_config.json".into(), document(servers)?);
    Some(files)
}

fn render(home: &Path, target: &Path, edition: Edition, native: bool) -> Option<Payload> {
    let mut files = documents(home, target, edition, native, Some(SERVER))?;
    files.insert("plugin.json".into(), manifest(edition)?);
    // Python setup checks its templates, and only the manifest at the destination.
    files.insert(
        PLUGIN_SKILL.into(),
        include_bytes!("../../../../skills/antigravity-auto-resume/SKILL.md").to_vec(),
    );
    // The release can recognize older plugins by their published digests.
    // Only the comparison builds need their source or the other edition's skill.
    #[cfg(aar_standard_release)]
    if !native || edition != Edition::Standard {
        return None;
    }
    #[cfg(not(aar_standard_release))]
    if !native {
        for (name, bytes) in [
            (
                "scripts/on_stop.py",
                template!("scripts/on_stop.py").as_slice(),
            ),
            (
                "sidecars/relay/run_relay.py",
                template!("sidecars/relay/run_relay.py").as_slice(),
            ),
            ("mcp/run_mcp.py", template!("mcp/run_mcp.py").as_slice()),
        ] {
            files.insert(name.into(), bytes.to_vec());
        }
    }
    #[cfg(not(aar_standard_release))]
    if edition == Edition::Advanced {
        files.insert(
            ADVANCED_PLUGIN_SKILL.into(),
            include_bytes!("../../../../advanced/skills/antigravity-auto-resume-advanced/SKILL.md")
                .to_vec(),
        );
    }
    Some(files)
}

/// The static inputs that must come from the same release as this
/// renderer. The manifest and skills are already in the rendered files.
pub const TEMPLATES: [(&str, &[u8]); 3] = [
    ("hooks.json", template!("hooks.json")),
    (
        "sidecars/relay/sidecar.json",
        template!("sidecars/relay/sidecar.json"),
    ),
    ("mcp_config.json", template!("mcp_config.json")),
];

/// Supply the built GUI binaries from the trusted release.
pub fn payload(
    home: &Path,
    target: &Path,
    edition: Edition,
    relay: &[u8],
    stop: &[u8],
    mcp: &[u8],
) -> Option<Payload> {
    if relay.is_empty() || stop.is_empty() || mcp.is_empty() {
        return None;
    }
    let mut files = render(home, target, edition, true)?;
    files.insert(RELAY.into(), relay.to_vec());
    files.insert(STOP.into(), stop.to_vec());
    files.insert(MCP.into(), mcp.to_vec());
    Some(files)
}

pub fn python(home: &Path, target: &Path, edition: Edition) -> Option<Payload> {
    render(home, target, edition, false)
}

/// Every published plugin as its installer left it here, in each edition it was published in, for
/// `plug_inst::Site::with_originals`. An edition change meets the other edition's.
pub fn originals(home: &Path, target: &Path) -> Option<Vec<Original>> {
    let mut found = Vec::new();
    for release in &published::RELEASES {
        for (edition, manifest) in release.manifests() {
            let mut files = Original::new();
            for (name, bytes) in documents(home, target, edition, false, release.server)? {
                files.insert(name, win::digest(&bytes)?);
            }
            files.insert("plugin.json".into(), manifest.into());
            for (name, digest) in release.fixed(edition) {
                files.insert(name.into(), digest.into());
            }
            found.push(files);
        }
    }
    Some(found)
}
