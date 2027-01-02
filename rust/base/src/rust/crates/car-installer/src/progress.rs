//! InstallerProgress. Order is significant: the earlier "Installing"
//! matches "Installing program files" too. Never sort or take longest prefix.
use crate::{Flow, Mode};
use car_ui::controls::step::Stage;
pub const VARIABLE: &str = car_brand::names::ENV_PROGRESS_LINES;
pub type Milestone = (&'static str, f64, &'static str);
use car_brand::product_text;

fn extra(mode: Mode) -> &'static str {
    match mode {
        Mode::Install => product_text!(setup_install_lines, ""),
        Mode::Update => product_text!(setup_update_lines, ""),
        Mode::Uninstall => product_text!(setup_remove_lines, ""),
    }
}

fn merge(base: &[Milestone], rows: &'static str) -> Option<Vec<Milestone>> {
    let mut table = base.to_vec();
    for row in rows.split(';') {
        let (share, rest) = row.split_once('|')?;
        let (step, prefix) = rest.split_once('|')?;
        let at = share.parse::<f64>().ok()?;
        if !(0.0..=1.0).contains(&at)
            || prefix.trim().is_empty()
            || step.is_empty()
            || !step.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        {
            return None;
        }
        let index = table.partition_point(|m| m.1 <= at);
        table.insert(index, (prefix, at, step));
    }
    Some(table)
}

pub fn milestones(mode: Mode) -> &'static [Milestone] {
    use std::sync::OnceLock;
    static INSTALL: OnceLock<Vec<Milestone>> = OnceLock::new();
    static UPDATE: OnceLock<Vec<Milestone>> = OnceLock::new();
    static REMOVE: OnceLock<Vec<Milestone>> = OnceLock::new();
    let (base, cache) = match mode {
        Mode::Install => (const { selected(Mode::Install) }, &INSTALL),
        Mode::Update => (const { selected(Mode::Update) }, &UPDATE),
        Mode::Uninstall => (const { selected(Mode::Uninstall) }, &REMOVE),
    };
    let rows = extra(mode);
    if rows.is_empty() {
        return base;
    }
    cache.get_or_init(|| merge(base, rows).unwrap_or_else(|| base.to_vec()))
}

#[test]
fn setup_product_valid_lines() {
    for mode in [Mode::Install, Mode::Update, Mode::Uninstall] {
        let rows = extra(mode);
        assert!(rows.is_empty() || merge(&[], rows).is_some(), "{rows}");
    }
    for bad in [
        "NaN|step|line",
        "1.1|step|line",
        "0.2||x",
        "0.4|step|",
        "0.3|step",
    ] {
        assert!(merge(&[], bad).is_none());
    }
}

// The three call sites above evaluate this at compile time. No product
// filters or carries another installer's registration steps at runtime.
const fn selected(mode: Mode) -> &'static [Milestone] {
    if car_brand::names::IS_CODEX {
        match mode {
            Mode::Install => &[
                ("edition: ", 0.27, "codex"),
                ("[ok] Found Codex", 0.30, "prepare"),
                ("Installing program files", 0.33, "prepare"),
                ("Updating program files", 0.33, "prepare"),
                ("Stopping the running watcher", 0.40, "watcher"),
                ("Closing the Dashboard", 0.45, "dashboard"),
                ("Copying the program files into place", 0.50, "files"),
                ("[ok] Bundled Python", 0.60, "plugin"),
                ("[ok] The program files are in place", 0.60, "plugin"),
                ("Registering the Codex plugin", 0.62, "plugin"),
                ("Setting up the watcher", 0.78, "setup"),
                ("Checking the installation", 0.92, "check"),
            ],
            Mode::Update => &[
                ("Asking github.com which release is newest", 0.05, "ask"),
                (
                    "Asking api.github.com for this repository's list of releases",
                    0.05,
                    "ask",
                ),
                (
                    "Asking api.github.com for this repository's whole list of releases",
                    0.05,
                    "ask",
                ),
                ("Downloading v", 0.10, "download"),
                ("SHA-256 ", 0.25, "verify"),
                ("[ok] SHA-256", 0.25, "verify"),
                ("[ok] Archive contents verified", 0.30, "verify"),
                ("Installing", 0.35, "prepare"),
                ("[ok] Found Codex", 0.40, "prepare"),
                ("Updating program files", 0.45, "prepare"),
                ("Installing program files", 0.45, "prepare"),
                ("Stopping the running watcher", 0.50, "watcher"),
                ("Closing the Dashboard", 0.53, "dashboard"),
                ("Copying the program files into place", 0.57, "files"),
                ("[ok] Bundled Python", 0.65, "plugin"),
                ("[ok] The program files are in place", 0.65, "plugin"),
                ("Registering the Codex plugin", 0.68, "plugin"),
                ("Setting up the watcher", 0.80, "setup"),
                ("Checking the installation", 0.92, "check"),
            ],
            Mode::Uninstall => &[
                ("Closing the Dashboard", 0.05, "dashboard"),
                ("Removing the watcher, autostart", 0.15, "unregister"),
                ("Asking Codex which plugins it has", 0.30, "codex_wait"),
                ("Removing the Codex plugin", 0.40, "remove_plugin"),
                ("The Codex plugin is not installed", 0.40, "remove_plugin"),
                ("Removing the marketplace", 0.50, "remove_plugin"),
                ("Removing program files", 0.60, "remove_files"),
                ("Releasing the files", 0.70, "remove_files"),
                ("Removed", 0.95, "finishing"),
            ],
        }
    } else {
        match mode {
            Mode::Install => &[
                ("Installing program files", 0.33, "prepare"),
                ("Updating program files", 0.33, "prepare"),
                ("Stopping the running watcher", 0.40, "watcher"),
                ("Closing the Dashboard", 0.45, "dashboard"),
                ("Copying the program files into place", 0.50, "files"),
                ("Setting up the watcher", 0.78, "setup"),
                ("Checking the installation", 0.92, "check"),
            ],
            Mode::Update => &[
                ("Asking github.com which release is newest", 0.05, "ask"),
                (
                    "Asking api.github.com for this repository's list of releases",
                    0.05,
                    "ask",
                ),
                (
                    "Asking api.github.com for this repository's whole list of releases",
                    0.05,
                    "ask",
                ),
                ("Downloading v", 0.10, "download"),
                ("SHA-256 ", 0.25, "verify"),
                ("[ok] SHA-256", 0.25, "verify"),
                ("[ok] Archive contents verified", 0.30, "verify"),
                ("Installing", 0.35, "prepare"),
                ("Updating program files", 0.45, "prepare"),
                ("Installing program files", 0.45, "prepare"),
                ("Stopping the running watcher", 0.50, "watcher"),
                ("Closing the Dashboard", 0.53, "dashboard"),
                ("Copying the program files into place", 0.57, "files"),
                ("Setting up the watcher", 0.80, "setup"),
                ("Checking the installation", 0.92, "check"),
            ],
            Mode::Uninstall => &[
                ("Closing the Dashboard", 0.05, "dashboard"),
                ("Removing the watcher, autostart", 0.15, "unregister"),
                ("Removing program files", 0.60, "remove_files"),
                ("Releasing the files", 0.70, "remove_files"),
                ("Removed", 0.95, "finishing"),
            ],
        }
    }
}

pub fn counted(line: &str) -> Option<(&str, i32, i32)> {
    let (step, pair) = line.trim().strip_prefix("progress: ")?.split_once(' ')?;
    let (d, t) = pair.split_once('/')?;
    if step.is_empty()
        || !step.bytes().all(|c| c.is_ascii_lowercase() || c == b'_')
        || !d.bytes().chain(t.bytes()).all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let (done, total) = (d.parse().ok()?, t.parse().ok()?);
    (total > 0 && done <= total).then_some((step, done, total))
}
#[derive(Debug, Clone)]
pub struct Progress {
    pub step: &'static str,
    pub at: f64,
    reached: f64,
    visited: Vec<&'static str>,
}
impl Progress {
    pub fn new(f: &Flow) -> Self {
        let mut p = Self {
            step: "starting",
            at: 0.,
            reached: 0.,
            visited: vec![],
        };
        if f.relay {
            for &(_, at, step) in milestones(f.mode) {
                if step == "prepare" {
                    break;
                }
                p.visit(step, at);
            }
            p.visit("prepare", p.reached);
        }
        p
    }
    fn visit(&mut self, step: &'static str, at: f64) {
        self.at = self.at.max(at);
        self.reached = self.reached.max(at);
        self.step = step;
        if !self.visited.contains(&step) {
            self.visited.push(step)
        }
    }
    // Some adapters encounter the same sharing error again during publication.
    // Once changes have started, a retry could repeat an incomplete operation.
    pub(crate) fn before_changes(&self) -> bool {
        !self.visited.iter().any(|step| {
            matches!(
                *step,
                "watcher"
                    | "dashboard"
                    | "files"
                    | "plugin"
                    | "setup"
                    | "check"
                    | "unregister"
                    | "remove_plugin"
                    | "remove_files"
                    | "finishing"
            )
        })
    }
    pub fn unpack(&mut self, share: f64) {
        let place = 0.25 * ((share * 1000.).round_ties_even() / 1000.).clamp(0., 1.);
        if place > self.at {
            self.visit("unpack", place)
        }
    }
    /// True for a machine count (including a count for another step): omit
    /// from both logs. A malformed count is an ordinary line.
    pub fn line(&mut self, mode: Mode, line: &str) -> bool {
        let table = milestones(mode);
        if let Some((key, done, total)) = counted(line) {
            if key == self.step {
                let next = table
                    .iter()
                    .map(|m| m.1)
                    .find(|p| *p > self.reached)
                    .unwrap_or(1.);
                let share = f64::from(done) / f64::from(total);
                self.at = self
                    .at
                    .max((self.reached + (next - self.reached) * share).min(0.99));
            }
            return true;
        }
        let said = line.trim();
        if let Some(&(_, at, step)) = table.iter().find(|m| said.starts_with(m.0)) {
            let pos = |key: &str| table.iter().position(|m| m.2 == key);
            // A setup uninstall can be a quarter done unpacking already.
            if at > self.reached || pos(step) > pos(self.step) {
                self.visit(step, at)
            }
        }
        false
    }
    pub fn listed(&self, f: &Flow) -> Vec<(&'static str, Stage)> {
        let mut keys = vec![];
        if f.unpacks || f.mode == Mode::Install {
            keys.push("unpack")
        }
        for &(_, _, key) in milestones(f.mode) {
            if !keys.contains(&key) {
                keys.push(key)
            }
        }
        let at = keys.iter().position(|k| *k == self.step);
        keys.into_iter()
            .enumerate()
            .filter_map(|(i, k)| {
                let visited = self.visited.contains(&k);
                let skip =
                    f.mode == Mode::Install && !f.upgrade() && matches!(k, "watcher" | "dashboard");
                let stage = match at {
                    Some(n) if i == n => Stage::Now,
                    Some(n) if i < n => visited.then_some(Stage::Done)?,
                    _ if skip && !visited => return None,
                    _ => Stage::Todo,
                };
                Some((k, stage))
            })
            .collect()
    }
}
