//! What this layer needs from the app whose conversations are continued, as one object. Codex's is [`codex`]; another
//! product hands its own to [`crate::host::SystemHost::for_app`] and Codex's reader is then never asked anything.
//!
//! Something the product has no notion of is said as absent (`None`, or a refusal), and the caller shows that: a list
//! without names, no compatibility summary. Nothing here may answer "all is well" for a question it cannot ask.
//!
//! The watcher asks for more over the same object: car-watcher `parts::AppParts`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use car_machine::json::{Map, Str, Value};
use car_policy::settings::os::Os;

use crate::host::{Host, Raised};

pub mod codex;
pub mod shared;

/// The status of a compatibility view of a product that keeps no such data.
pub const NOT_OFFERED: &str = "not_offered";

/// The words a reader says of what its records hold after a turn ([`crate::host::Judge`]'s evidence). Only the first
/// retires a record; any other word leaves it waiting.
pub mod evidence {
    pub const LATER_MESSAGE: &str = "later_message";
    pub const TOO_LARGE: &str = "too_large";
    pub const UNREADABLE: &str = "unreadable";
    pub const ROLLED_BACK: &str = "rolled_back";
}

/// Names for conversations, read only. For display and the project rules: never evidence for a send.
pub trait Names: Send {
    /// `{"name", "project", "cwd_basename"}` of each conversation, empty where one could not be read.
    fn identities(&self, threads: &[&str]) -> BTreeMap<String, Map>;
    /// The project a conversation is filed under; None where there is none or it cannot be read (nothing is then saved).
    fn project_key(&self, thread: &str) -> Option<String>;
    /// The same questions for another data folder of the app; None where it cannot be read.
    fn elsewhere(&self, home: &str) -> Option<Box<dyn Names>>;
}

/// This installation, as the compatibility calls need it.
pub struct Installed<'a> {
    pub project_root: &'a str,
    pub version: String,
    pub now: f64,
}

/// The app in use as a product's own view names it.
pub struct Reported {
    /// In the spelling the own report writes (`report_version_form`); any other is as good as no view.
    pub version: String,
    /// The capabilities this reading itself checked, by their names in the own report.
    pub checked: Vec<&'static str>,
}

/// The data that says which versions of the app are known to work.
pub trait Compatibility {
    /// Finish the display after local counts are known. Bundles use the plain report.
    fn with_counts(&self, view: Value) -> Value {
        view
    }
    /// The last report as a reader checks it; Null where nothing could be made of it.
    fn view(&self, at: &Installed<'_>, state_dir: &Path, settings: &Map) -> Value;
    /// A check made now and written nowhere.
    fn live(
        &self,
        at: &Installed<'_>,
        state_dir: &Path,
        home: &str,
        explicit: &Value,
    ) -> Result<Value, Raised>;
    fn import(
        &self,
        at: &Installed<'_>,
        state_dir: &Path,
        target: &Str,
        origin: &Value,
    ) -> Result<Value, Raised>;
    fn refresh(&self, project_root: &str, home: &Path) -> Result<Value, Raised>;
    /// What a view says of the app in use, for the own report and the ordinary
    /// "worked here". For a product whose view is not Codex's (`status`, then the
    /// engine under its own key). None reads the view as Codex's.
    fn reported(&self, _view: &Value) -> Option<Reported> {
        None
    }
    /// A product with a different version spelling, store or evidence format
    /// counts its own verified version. Return Some(Worked::unavailable()) for
    /// uncertain evidence. None selects the original engine-log reader.
    fn worked_here(
        &self,
        _view: &Value,
        _paths: &car_config::Paths,
    ) -> Option<crate::worked::Worked> {
        None
    }
    /// What a model may read of a view, or None.
    fn summary(&self, view: &Value) -> Option<Value>;
}

/// One product's answers. Shared by the threads of the program, so it holds no reader of its own: [`Parts::names`]
/// makes one each time, and the caller decides how long it lives.
pub trait Parts: Send + Sync {
    /// The product's word. Codex's readers refuse to open where this is not theirs.
    fn app(&self) -> &'static str;
    /// The app's data folder, which the watcher locks and reads.
    fn home(&self) -> String;
    /// Current key first, then proven aliases of this folder. Some(empty) means no
    /// match. None retains the original primary and Settings conventions.
    fn record_keys(&self, _home: &str, _primary: bool) -> Option<Vec<String>> {
        None
    }
    /// Public desktop facts for status and checkup. Include a relay state for
    /// display (`relay_word`, or `relay`), version and quota_found where known.
    /// None omits this section. A failed probe should return unknown fields.
    /// `home` is the app's data folder; `paths` is this product's own home, and
    /// [`car_config::Paths::project_root`] the installation it runs from.
    fn desktop(&self, _home: &str, _paths: &car_config::Paths) -> Option<Map> {
        None
    }
    /// A product with its own plugin reader reports even a missing copy, with
    /// matches=false and a reason. None uses the standard edition cache.
    /// `paths` is this product's own home, which a registration may be bound to.
    fn plugin_copy(
        &self,
        _home: &str,
        _installed: &str,
        _paths: &car_config::Paths,
    ) -> Option<Value> {
        None
    }
    /// A folder this account names for the app elsewhere. None is safe: it is only ever an offer in Settings.
    fn account_home(&self) -> Option<String> {
        None
    }
    /// Folders the app itself lists. None is safe for the same reason.
    fn known_homes(&self, _host: &dyn Host) -> Vec<Str> {
        Vec::new()
    }
    /// `chains`: the file of ids that belong together, where the caller may add to it.
    fn names(
        &self,
        os: Arc<dyn Os + Send + Sync>,
        home: &str,
        chains: Option<&str>,
    ) -> Option<Box<dyn Names>>;
    /// None: this product keeps no such data, and every surface leaves it out.
    fn compatibility(&self) -> Option<&dyn Compatibility>;
    /// Whether the app runs now; None where that cannot be told.
    fn app_running(&self) -> Option<bool>;
    /// What was last written about how the app stores its history; Null where nothing was.
    fn layout(&self, file: &str) -> Value;
}

/// The view of a product with no compatibility data: nothing found, nothing verified, and why.
pub(crate) fn no_view() -> Value {
    let mut view = Map::new();
    view.insert(Str::from("status"), Value::from(NOT_OFFERED));
    view.insert(Str::from("overall"), Value::from("unknown"));
    Value::Object(view)
}

pub(crate) fn no_compatibility() -> Raised {
    Raised::new(
        "NotImplementedError",
        "this app has no compatibility data to check",
    )
}
