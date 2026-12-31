//! InstallerFlow and SetupWindow.FlowFor. The caller supplies observations from
//! the verified archive and the selected home, including the interrupted record.
use car_machine::json::{self, Value};

pub const NOT_STARTED: i32 = -1;
pub const STILL_RUNNING: i32 = -2;
pub const LATER: i32 = -3;
pub const HANDED_OVER: i32 = -4;
pub const CANCELLED: i32 = 47;
pub const DELETE_SINCE: &str = "0.6.22-beta";
pub const SCRIPT_MS: u64 = 1_800_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Install,
    Update,
    Uninstall,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Welcome,
    Options,
    Maintain,
    Confirm,
    Progress,
    Notes,
    Finish,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edition {
    #[default]
    Standard,
    Advanced,
}

impl Edition {
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "standard" => Some(Self::Standard),
            "advanced" => Some(Self::Advanced),
            _ => None,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Standard => "edition.standard",
            Self::Advanced => "edition.advanced",
        }
    }
}

pub fn version(manifest: &str) -> String {
    if let Ok(Value::Object(m)) = &json::from_str(manifest.trim_start_matches('\u{feff}'))
        && let Some(Value::Str(s)) = m.get("version")
    {
        return s.as_str().unwrap_or_default().to_owned();
    }
    String::new()
}

#[derive(Clone, Default, Debug)]
pub struct Facts {
    pub home: String,
    pub edition: Edition,
    pub version: String,
    pub installed: Option<Edition>,
    pub from: String,
    pub shortcut: bool,
    pub accounts: bool,
    pub removal_identity: String,
    pub sign_in_left: Option<bool>,
    pub choices_left: bool,
    pub inside: Option<String>,
    /// Only supply a record when the app marker exists or the manifest is missing.
    /// A pending record already checked against the app marker and manifest.
    pub interrupted: Option<String>,
}

// ReadAllText recognises a byte order mark. Unmarked installer records are UTF-8.
pub(crate) fn record_text(bytes: &[u8]) -> Option<String> {
    let decode = match bytes {
        [0xff, 0xfe, ..] => u16::from_le_bytes,
        [0xfe, 0xff, ..] => u16::from_be_bytes,
        _ => {
            return std::str::from_utf8(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
                .ok()
                .map(str::to_owned);
        }
    };
    let (words, rest) = bytes[2..].as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    String::from_utf16(&words.iter().copied().map(decode).collect::<Vec<_>>()).ok()
}
impl Facts {
    pub fn pending(&mut self, record: Option<&str>, app_pending: bool, manifest: bool) {
        self.interrupted = record
            .filter(|_| !self.home.is_empty() && (app_pending || !manifest))
            .map(str::to_owned);
    }
    /// The reader supplies only regular, non-reparse records. No lookup or
    /// link following happens in the flow.
    pub fn kept(&mut self, sign_in: Option<&[u8]>, edition: Option<&[u8]>, advanced_state: bool) {
        fn note(bytes: Option<&[u8]>) -> Option<String> {
            Some(
                record_text(bytes.filter(|b| b.len() <= 64)?)?
                    .trim()
                    .to_owned(),
            )
        }
        self.sign_in_left = match note(sign_in).as_deref() {
            Some("on") => Some(true),
            Some("off") => Some(false),
            _ => None,
        };
        self.choices_left = advanced_state && note(edition).as_deref() == Some("advanced");
    }
}
pub fn home_from(plugin: &str, profile: &str) -> std::path::PathBuf {
    if plugin.trim().is_empty() {
        std::path::Path::new(profile).join(car_brand::names::INSTALL_ROOT)
    } else {
        plugin.into()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answers {
    pub sign_in: bool,
    pub change: bool,
    pub delete_accounts: bool,
    pub purge: bool,
    pub open: bool,
    pub shortcut: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Make,
    Remove,
}

#[derive(Clone, Debug)]
pub struct Flow {
    pub mode: Mode,
    pub facts: Facts,
    pub answers: Answers,
    pub maintaining: bool,
    pub another: bool,
    pub unpacks: bool,
    pub relay: bool,
    pub notes: Option<String>,
}

fn has(args: &[&str], key: &str) -> bool {
    args.iter().any(|a| a.eq_ignore_ascii_case(key))
}

impl Flow {
    pub fn new(mode: Mode, facts: Facts) -> Self {
        Self {
            mode,
            answers: Answers {
                sign_in: facts.sign_in_left != Some(false),
                change: false,
                delete_accounts: false,
                purge: false,
                open: true,
                shortcut: facts.shortcut,
            },
            facts,
            maintaining: false,
            another: false,
            unpacks: false,
            relay: false,
            notes: None,
        }
    }
    /// For the interactive setup entry only. Silent and hook invocations never
    /// construct a window. The caller validates its command line before this.
    pub fn setup(mut facts: Facts, args: &[&str]) -> Self {
        let mode = if has(args, "-Uninstall") {
            Mode::Uninstall
        } else {
            Mode::Install
        };
        if mode == Mode::Install
            && let Some(record) = facts.interrupted.take()
            && let [before, _, startup, from] = record.split(' ').collect::<Vec<_>>().as_slice()
        {
            facts.installed = Edition::named(before);
            facts.from = (*from).into();
            if matches!(*before, "first" | "first-advanced") {
                facts.sign_in_left = Some(*startup == "on");
                facts.choices_left = *before == "first-advanced";
            }
        }
        let mut f = Self::new(mode, facts);
        f.answers.sign_in &= !has(args, "-SkipStartup");
        f.answers.change = has(args, "-AllowEditionChange");
        f.answers.delete_accounts = has(args, "-DeleteSavedAccounts");
        f.answers.purge = has(args, "-Purge");
        f.unpacks = true;
        f.maintaining = mode == Mode::Install
            && f.upgrade()
            && !f.edition_change()
            && !f.facts.from.is_empty()
            && f.facts.from == f.facts.version;
        f
    }
    pub fn update(facts: Facts, another: bool) -> Self {
        Self {
            another,
            ..Self::new(Mode::Update, facts)
        }
    }
    pub fn progress_window(facts: Facts, args: &[&str]) -> Option<Self> {
        match args {
            ["--setup-progress", kind] => Self::handover(facts, kind),
            _ => None,
        }
    }
    pub fn handover(facts: Facts, kind: &str) -> Option<Self> {
        matches!(kind, "update" | "another" | "install").then(|| Self {
            relay: true,
            ..Self::update(facts, kind != "update")
        })
    }
    pub fn pages(&self) -> &'static [Page] {
        use Page::*;
        match self.mode {
            _ if self.maintaining => &[Maintain, Confirm, Progress, Finish],
            Mode::Update if self.another => &[Progress, Finish],
            Mode::Update => &[Progress, Notes, Finish],
            Mode::Uninstall => &[Confirm, Progress, Finish],
            Mode::Install => &[Welcome, Options, Progress, Finish],
        }
    }
    pub fn choose(&mut self, remove: bool) {
        if self.maintaining {
            self.mode = if remove {
                Mode::Uninstall
            } else {
                Mode::Install
            }
        }
    }
    pub fn upgrade(&self) -> bool {
        self.facts.installed.is_some()
    }
    pub fn repair(&self) -> bool {
        self.maintaining && self.mode == Mode::Install
    }
    pub fn edition_change(&self) -> bool {
        self.facts
            .installed
            .is_some_and(|e| e != self.facts.edition)
    }
    pub fn updates_installed(&self) -> bool {
        self.mode == Mode::Install
            && self.upgrade()
            && !self.edition_change()
            && !self.repair()
            && self.facts.from != self.facts.version
    }
    pub fn choices_come_back(&self) -> bool {
        self.mode == Mode::Install
            && !self.upgrade()
            && self.facts.edition == Edition::Advanced
            && self.facts.choices_left
    }
    pub fn offers_deletion(&self) -> bool {
        (self.mode == Mode::Install || self.another)
            && self.facts.edition == Edition::Standard
            && self.facts.installed == Some(Edition::Advanced)
            && car_brand::names::IS_CODEX
            && self.facts.accounts
    }
    pub fn can_start(&self) -> bool {
        self.mode != Mode::Install || !self.edition_change() || self.answers.change
    }
    pub fn offers_shortcut(&self, code: i32) -> bool {
        code == 0 && self.mode != Mode::Uninstall && !self.another
    }
    pub fn know_shortcut(&mut self, there: bool) {
        self.facts.shortcut = there;
        self.answers.shortcut = there;
    }
    pub fn shortcut_change(&self) -> Option<Shortcut> {
        (self.facts.shortcut != self.answers.shortcut).then_some(if self.answers.shortcut {
            Shortcut::Make
        } else {
            Shortcut::Remove
        })
    }
    pub(crate) fn confirmation(&self) -> Option<String> {
        (self.mode == Mode::Uninstall).then(|| {
            format!(
                "{}|{}|{}",
                self.facts.removal_identity,
                u8::from(self.facts.accounts),
                u8::from(self.answers.purge)
            )
        })
    }
    /// The window owns these six switches. Unanswered words keep their order.
    pub fn switches(&self, given: &[&str]) -> Vec<String> {
        let mut out = Vec::new();
        match self.mode {
            Mode::Uninstall => {
                out.push("-Uninstall");
                if self.answers.purge {
                    out.push("-Purge")
                }
            }
            Mode::Install => {
                if !self.upgrade() && !self.answers.sign_in {
                    out.push("-SkipStartup")
                }
                if self.edition_change() && self.answers.change {
                    out.push("-AllowEditionChange");
                    if self.offers_deletion() && self.answers.delete_accounts {
                        out.push("-DeleteSavedAccounts")
                    }
                }
            }
            Mode::Update => {}
        }
        let answered = [
            "-SkipStartup",
            "-AllowEditionChange",
            "-DeleteSavedAccounts",
            "-Silent",
            "-Uninstall",
            "-Purge",
        ];
        for &arg in given {
            if !has(&answered, arg) && !has(&out, arg) {
                out.push(arg)
            }
        }
        out.push("-Silent");
        out.into_iter().map(str::to_owned).collect()
    }
    pub fn heading(&self) -> &'static str {
        match self.mode {
            Mode::Uninstall => "installer.progress.removing",
            _ if self.repair() => "installer.progress.repairing",
            _ if self.another => "installer.progress.another",
            Mode::Update => "installer.progress.updating",
            _ if self.updates_installed() => "installer.progress.updating",
            _ => "installer.progress.installing",
        }
    }
}
