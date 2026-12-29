//! Files trusted by plug-inst. The two homes are the resolved product
//! folder and the final plugin folder, never the staging directory.
use super::{EDITION, RELAY_HOME, local, win};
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
const STOP: &str = "scripts/on_stop.exe";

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

fn render(home: &Path, target: &Path, edition: Edition, native: bool) -> Option<Payload> {
    let product = path(home)?;
    path(target)?;
    let python = path(&home.join("runtime/pythonw.exe"))?;
    let source = path(&home.join("app/src"))?;
    let script = path(&target.join("scripts/on_stop.py"))?;
    let mcp = path(&target.join("mcp/run_mcp.py"))?;
    let mut files = Payload::new();
    // The installer requires these two original script names even when
    // both commands point at executables. Nothing dispatches to them.
    for (name, bytes) in [
        ("plugin.json", MANIFEST),
        ("scripts/on_stop.py", template!("scripts/on_stop.py")),
        (
            "sidecars/relay/run_relay.py",
            template!("sidecars/relay/run_relay.py"),
        ),
        ("mcp/run_mcp.py", template!("mcp/run_mcp.py")),
        (
            PLUGIN_SKILL,
            include_bytes!("../../../../skills/antigravity-auto-resume/SKILL.md"),
        ),
    ] {
        files.insert(name.into(), bytes.to_vec());
    }
    let name = match edition {
        Edition::Standard => "standard",
        Edition::Advanced => {
            files.insert(
                ADVANCED_PLUGIN_SKILL.into(),
                include_bytes!(
                    "../../../../advanced/skills/antigravity-auto-resume-advanced/SKILL.md"
                )
                .to_vec(),
            );
            "advanced"
        }
    };
    let mut side: Value = serde_json::from_slice(template!("sidecars/relay/sidecar.json")).ok()?;
    let mut hooks: Value = serde_json::from_slice(template!("hooks.json")).ok()?;
    let mut servers: Value = serde_json::from_slice(template!("mcp_config.json")).ok()?;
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
    env.insert(EDITION.into(), name.into());
    *hooks.pointer_mut("/antigravity-auto-resume-passive-stop/Stop/0/command")? = hook.into();
    for server in servers.get_mut("mcpServers")?.as_object_mut()?.values_mut() {
        *server.get_mut("command")? = python.clone().into();
        *server.get_mut("cwd")? = product.clone().into();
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
    files.insert("sidecars/relay/sidecar.json".into(), document(side)?);
    files.insert("hooks.json".into(), document(hooks)?);
    files.insert("mcp_config.json".into(), document(servers)?);
    Some(files)
}

/// Supply the built GUI binaries from the trusted release.
pub fn payload(
    home: &Path,
    target: &Path,
    edition: Edition,
    relay: &[u8],
    stop: &[u8],
) -> Option<Payload> {
    if relay.is_empty() || stop.is_empty() {
        return None;
    }
    let mut files = render(home, target, edition, true)?;
    files.insert(RELAY.into(), relay.to_vec());
    files.insert(STOP.into(), stop.to_vec());
    Some(files)
}

pub fn python(home: &Path, target: &Path, edition: Edition) -> Option<Payload> {
    render(home, target, edition, false)
}

pub fn original(home: &Path, target: &Path, edition: Edition) -> Option<Original> {
    python(home, target, edition)?
        .into_iter()
        .map(|(name, bytes)| Some((name, win::digest(&bytes)?)))
        .collect()
}
