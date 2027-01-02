//! One desktop. Labels are local display data, never a way to find a recipient.
use crate::{
    compat::{self, Desktop},
    starts,
};
use antigravity_io::{
    data::{Home, summaries::Summaries},
    home,
    relay::plugin,
};
use app_antigravity::{
    listing,
    readiness::plugin::{Edition, PluginCopy},
    relay::name::HomeKind,
    task::row_project_key,
};
use app_contract::ids::{ConversationId, ProductId};
use car_config::Paths;
use car_control::parts::{Compatibility, Names, Parts};
use car_machine::json::{Map, Value};
use car_policy::settings::os::Os;
use car_watcher::clock::wall;
use host_proc::antigravity::Choice;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

#[derive(Default)]
pub struct Antigravity {
    pub(crate) report: Option<Arc<crate::history::Observation>>,
    pub(crate) program: Option<BoundFinder>,
    pub(crate) command_program: Option<PathBuf>,
    pub(crate) updated: Updated,
    pub(crate) watcher_state: Arc<Mutex<Option<PathBuf>>>,
    pub(crate) rows: bool,
    /// Where Antigravity keeps its data. None: where this account has it.
    home: Option<PathBuf>,
    isolated: bool,
}

/// The version this product was updated from while Antigravity still runs its old relay. The watcher's look sets it and
/// its self-check says it; another process has no look of its own and says nothing.
#[derive(Clone, Default)]
pub(crate) struct Updated(Arc<Mutex<Option<String>>>);

impl Updated {
    pub(crate) fn set(&self, from: Option<String>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = from;
    }
    fn get(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

// The DLL receives its product folder in the start request, after the parts are made.
pub type BoundFinder = Arc<dyn Fn(&Path) -> Option<Arc<antigravity_cli::Program>> + Send + Sync>;

impl Antigravity {
    /// The caller supplies the approved quota program, and is asked again while there is none. Finding a file for display
    /// alone never authorizes running it.
    pub fn with_quota(find: BoundFinder) -> Self {
        Self {
            program: Some(find),
            ..Self::default()
        }
    }
    /// A path for local display only. Shared settings cannot select this program.
    pub fn with_command_program(mut self, path: Option<PathBuf>) -> Self {
        self.command_program = path;
        self
    }

    /// The compatibility view carries the rows of the window's card too.
    pub fn with_rows(mut self) -> Self {
        self.rows = true;
        self
    }

    /// A command can select another store while still asking about the installed app.
    /// Remote and legacy foreign paths are refused here and never fall back to the account home.
    pub fn with_desktop(mut self, home: PathBuf) -> Self {
        self.home = Some(if valid_desktop_home(&home) {
            home
        } else {
            PathBuf::new()
        });
        self
    }
    /// The same product over another folder than this account's. It takes no look at the Antigravity on this PC, whose
    /// folder that is not.
    pub fn keeping_data_in(home: &Path) -> Self {
        Self {
            home: Some(home.to_owned()),
            isolated: true,
            ..Self::default()
        }
    }
    pub(crate) fn app_here(&self) -> Option<Choice> {
        (!self.isolated).then(compat::discover).flatten()
    }
}

/// Whether a candidate Antigravity data folder is local and not a foreign profile (`.codex`, `.codex-auto-resume`).
pub fn valid_desktop_home(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    path.is_absolute()
        && !text.starts_with(['\\', '/'])
        && !app_antigravity::forbidden::is_forbidden(text, true)
}

fn default_home(get: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let env = |key| get(key).filter(|value| !value.is_empty());
    let profile = || {
        env("USERPROFILE").or_else(|| Some(format!("{}{}", env("HOMEDRIVE")?, env("HOMEPATH")?)))
    };
    let configured = env(product_names::ENV_CODEX_HOME);
    let raw = configured
        .clone()
        .or_else(|| env("USERPROFILE"))
        .or_else(|| env("HOME"))
        .or_else(profile)?;
    let mut path = PathBuf::from(&raw);
    if let Ok(tail) = path.strip_prefix("~") {
        path = PathBuf::from(profile()?).join(tail);
    }
    if configured.is_none() {
        path.push(r".gemini\antigravity");
    }
    // Never let a missing profile, a relative override, a remote share or a legacy foreign folder select a home.
    valid_desktop_home(&path).then_some(path)
}

fn desktop_home() -> Option<PathBuf> {
    // A non-text override must not fall through to a different home.
    let invalid = std::cell::Cell::new(false);
    let path = default_home(|name| {
        std::env::var_os(name)?
            .into_string()
            .map_err(|_| invalid.set(true))
            .ok()
    })?;
    (!invalid.get()).then_some(path)
}

impl Parts for Antigravity {
    // The core asks for the product's word here, not for the name of its app.
    #[expect(clippy::misnamed_getters)]
    fn app(&self) -> &'static str {
        car_brand::names::THIS.id
    }
    fn home(&self) -> String {
        self.home
            .clone()
            .or_else(desktop_home)
            .and_then(|path| path.into_os_string().into_string().ok())
            .unwrap_or_default()
    }
    /// The one key a record of this folder carries, the main one's too (`rescan.sources_for`). None of it where the
    /// folder cannot be named.
    fn record_keys(&self, home: &str, _: bool) -> Option<Vec<String>> {
        let key = home::key(HomeKind::Record, Path::new(home));
        Some(key.into_iter().collect())
    }
    fn names(
        &self,
        _: Arc<dyn Os + Send + Sync>,
        home: &str,
        _: Option<&str>,
    ) -> Option<Box<dyn Names>> {
        Some(Box::new(Labels(Home::open(Path::new(home)).ok()?)))
    }
    fn compatibility(&self) -> Option<&dyn Compatibility> {
        Some(self)
    }
    fn desktop(&self, home: &str, paths: &Paths) -> Option<Map> {
        let state = Path::new(&paths.state_dir);
        let found = Desktop::read(self.app_here(), state, home, None, wall());
        found.shown(paths.project_root()?.to_str()?, state)
    }
    fn plugin_copy(&self, home: &str, installed: &str, paths: &Paths) -> Option<Value> {
        let edition = match installed {
            "advanced" => Edition::Advanced,
            _ => Edition::Standard,
        };
        let home = Some(Path::new(home)).filter(|home| home.is_absolute());
        let copy = plugin::plugin_copy(home, Path::new(&paths.home), edition);
        let (word, matches) = match copy {
            PluginCopy::Present { edition, matches } => (Some(edition), matches),
            PluginCopy::OtherInstallation(edition) => (Some(edition), false),
            PluginCopy::Missing | PluginCopy::Unreadable => (None, false),
        };
        let mut said = Map::from_iter([
            ("installed".into(), installed.into()),
            (
                "copy".into(),
                word.map_or(Value::Null, |word| word.as_str().into()),
            ),
            ("matches".into(), matches.into()),
            ("state".into(), copy.as_str().into()),
        ]);
        if !matches {
            // The window's sentence for it (`diag.plugin_copy.<reason>`).
            let reason = match copy {
                PluginCopy::Present { .. } => "mismatch",
                _ => copy.as_str(),
            };
            said.insert("reason".into(), reason.into());
        }
        Some(Value::Object(said))
    }
    fn app_running(&self) -> Option<bool> {
        running(starts().as_deref())
    }
    /// Antigravity has no layout to test. The self-check takes the update's own warning from the same answer.
    fn layout(&self, _: &str) -> Value {
        self.updated.get().map_or(Value::Null, |from| {
            Value::Object(Map::from_iter([
                ("unpaired_after_update".into(), true.into()),
                ("updated_from".into(), from.into()),
            ]))
        })
    }
}

pub(crate) fn running(processes: Option<&[Option<u64>]>) -> Option<bool> {
    listing::Desktop::read(processes, None).running
}

struct Labels(Home);

impl Names for Labels {
    fn identities(&self, threads: &[&str]) -> BTreeMap<String, Map> {
        let mut out = BTreeMap::new();
        if threads.is_empty() {
            return out;
        }
        let Ok((rows, _)) = Summaries::open(&self.0).and_then(|db| db.all()) else {
            return out;
        };
        let wanted: BTreeSet<_> = threads.iter().copied().collect();
        for summary in rows {
            let Some(row) = summary.row.filter(|row| !row.is_subagent()) else {
                continue;
            };
            if wanted.contains(row.conversation.as_str()) {
                let labels = listing::labels(Some(&row));
                let text = |label: Option<String>| label.map_or(Value::Null, Value::from);
                let mut fields = Map::new();
                fields.insert("name".into(), text(labels.name));
                fields.insert("project".into(), text(labels.project));
                // The desktop puts the last folder name in project.
                fields.insert("cwd_basename".into(), Value::Null);
                out.insert(row.conversation, fields);
            }
        }
        out
    }
    fn project_key(&self, thread: &str) -> Option<String> {
        let id = ConversationId::read(ProductId::Antigravity, thread)?;
        let summary = Summaries::open(&self.0).ok()?.one(&id).ok()??;
        row_project_key(summary.row.as_deref())
    }
    fn elsewhere(&self, _: &str) -> Option<Box<dyn Names>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_desktop() {
        assert_eq!(Antigravity::default().app(), "antigravity");
        assert_eq!(Antigravity::default().account_home(), None);
        assert_eq!(Antigravity::default().layout("unused"), Value::Null);
        let path = |named: &str| {
            default_home(|key| match key {
                "ANTIGRAVITY_HOME" => Some(named.to_owned()),
                "USERPROFILE" => Some(r"D:\example".to_owned()),
                _ => None,
            })
        };
        assert_eq!(path(""), Some(r"D:\example\.gemini\antigravity".into()));
        assert_eq!(path(r"~\other"), Some(r"D:\example\other".into()));
        assert_eq!(path(r"D:\other"), Some(r"D:\other".into()));
        assert_eq!(path("relative"), None);
        assert_eq!(default_home(|_| None), None);
    }

    #[test]
    fn legacy_and_remote_desktop_homes_refused() {
        let env_path = |named: &str| {
            default_home(|key| match key {
                "ANTIGRAVITY_HOME" => Some(named.to_owned()),
                "USERPROFILE" => Some(r"C:\Users\Example User".to_owned()),
                _ => None,
            })
        };
        for bad in [
            r"C:\Users\Example User\.codex",
            r"C:\Users\Example User\.codex-auto-resume",
            r"\\server\share\desktop",
            r"relative\desktop",
        ] {
            assert_eq!(env_path(bad), None, "{bad}");
            assert!(!valid_desktop_home(Path::new(bad)), "{bad}");
            let product = Antigravity::default().with_desktop(PathBuf::from(bad));
            assert_eq!(product.home(), "", "{bad}");
        }
    }

    #[test]
    fn process_read() {
        assert_eq!(running(None), None);
        assert_eq!(running(Some(&[])), Some(false));
        assert_eq!(running(Some(&[None])), Some(true));
    }

    #[test]
    fn summary_labels_and_policy() {
        let fixture = crate::fixture::facts();
        let scratch = crate::fixture::Scratch::new("labels");
        let folder = &scratch.0;
        let db = rusqlite::Connection::open(folder.join("conversation_summaries.db")).unwrap();
        db.execute_batch(fixture["sql"].as_str().unwrap()).unwrap();
        drop(db);
        let reader = Labels(Home::open(folder).unwrap());
        let id = "11111111-1111-4111-8111-111111111111";
        let child = "22222222-2222-4222-8222-222222222222";
        let labels = reader.identities(&[id, child, "absent"]);
        assert_eq!(labels.len(), 1);
        for key in ["name", "project"] {
            assert_eq!(
                labels[id].get(key),
                Some(&Value::from(fixture["labels"][id][key].as_str().unwrap()))
            );
        }
        assert_eq!(labels[id].get("cwd_basename"), Some(&Value::Null));
        assert!(reader.identities(&[child]).is_empty());
        assert_eq!(
            reader.project_key(id).as_deref(),
            fixture["project"].as_str()
        );
        assert_eq!(reader.project_key(child), None);
        assert!(reader.elsewhere("unused").is_none());
    }
}
