//! The bootstrap's last lines and exit code together decide what the window offers.
use crate::{
    bootstrap::{End, Output},
    display::Words,
};

pub(super) fn tail(output: &str, errors: &str) -> String {
    let text = format!("{output}\n{errors}").replace('\r', "");
    let mut lines: Vec<_> = text
        .split('\n')
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("state: "))
        .rev()
        .take(3)
        .collect();
    lines.reverse();
    let units: Vec<_> = lines.join("\r\n").encode_utf16().collect();
    String::from_utf16_lossy(&units[units.len().saturating_sub(400)..])
}
fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
fn prerelease(s: &str) -> Option<&str> {
    let version = s.strip_prefix('v')?;
    let (base, suffix) = version.split_once('-')?;
    let number = |s: &str| digits(s) && (s.len() == 1 || !s.starts_with('0'));
    if base.split('.').count() != 3 || !base.split('.').all(|s| s.len() <= 6 && number(s)) {
        return None;
    }
    let kind = match suffix.split_once('.') {
        Some((k, n)) if n.len() <= 3 && number(n) && n != "0" && n != "1" => k,
        _ => suffix,
    };
    matches!(kind, "alpha" | "beta").then_some(version)
}
fn compatibility(s: &&str) -> bool {
    if *s == "unavailable" {
        return true;
    }
    let Some((kind, word)) = s.split_once(' ') else {
        return false;
    };
    (1..=40).contains(&word.len())
        && match kind {
            "refreshed" => digits(word),
            "refused" => word.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
            _ => false,
        }
}
#[derive(Debug, Default)]
pub(super) struct Update {
    pub outcome: &'static str,
    pub code: i32,
    pub current: String,
    pub latest: String,
    pub detail: String,
    pub compat: Option<String>,
    pub preview: Option<String>,
    pub releases: Option<String>,
}
impl Update {
    pub fn other(outcome: &'static str, detail: String) -> Self {
        Self {
            outcome,
            detail,
            ..Default::default()
        }
    }
    pub fn of(run: Output) -> Self {
        match run.end {
            End::Done(code) => Self::parse(code, &run.printed, &run.errors),
            End::Running => Self::other("running", String::new()),
            End::Incomplete => Self::other("incomplete", String::new()),
            End::Failed => Self::other("failed", run.errors),
        }
    }
    pub fn parse(code: i32, stdout: &str, stderr: &str) -> Self {
        let printed = stdout.replace('\r', "");
        let last = |prefix: &str| {
            printed
                .split('\n')
                .rev()
                .find_map(|l| l.trim().strip_prefix(prefix))
        };
        let fields: Vec<_> = last("update: ").unwrap_or_default().split(' ').collect();
        let outcome = match (code, fields[0]) {
            (0, "current") => "current",
            (10, "available") => "available",
            (11, "newer-local") => "newer-local",
            (12, "unavailable") => "unavailable",
            (0, "available") => "installed",
            (16, "later") => "later",
            (17, "handover") if fields.len() == 4 && fields[3] == "0" => "handover",
            (17, "handover") if fields.len() == 4 => "handover-unfinished",
            _ => "failed",
        };
        let code = if outcome == "handover-unfinished" {
            match fields[3].parse::<i32>() {
                Ok(i32::MIN | -4..=0) | Err(_) => 1,
                Ok(value) => value,
            }
        } else {
            code
        };
        Self {
            outcome,
            code,
            current: fields.get(1).unwrap_or(&"").to_string(),
            latest: fields.get(2).unwrap_or(&"").to_string(),
            detail: tail(stdout, stderr),
            compat: last("compatibility: ")
                .filter(compatibility)
                .map(String::from),
            preview: last("prerelease: ").and_then(prerelease).map(String::from),
            releases: last("releases: ")
                .filter(|s| {
                    matches!(*s, "unread" | "rate-limited unknown")
                        || s.strip_prefix("rate-limited ")
                            .is_some_and(|n| (9..=11).contains(&n.len()) && digits(n))
                })
                .map(String::from),
        }
    }
    /// The code the setup window ends an update's run on: the window's own where the run has none to give.
    pub fn ending(&self) -> i32 {
        use car_installer::{HANDED_OVER, LATER, NOT_STARTED, STILL_RUNNING};
        match self.outcome {
            "installed" => 0,
            "later" => LATER,
            "handover" => HANDED_OVER,
            "running" => STILL_RUNNING,
            "incomplete" => NOT_STARTED,
            _ if self.code == 0 => 1,
            _ => self.code,
        }
    }
    pub fn fact(&self, w: &Words<'_>) -> String {
        match self.outcome {
            "current" => w.s("diag.update_current"),
            "available" | "later" | "handover-unfinished" => {
                w.field("diag.update_available", "version", &self.latest)
            }
            "newer-local" => w.field("diag.update_newer_local", "version", &self.latest),
            "installed" => w.field("diag.update_installed", "version", &self.latest),
            _ => w.s("diag.update_unavailable"),
        }
    }
    pub fn words(&self, w: &Words<'_>) -> String {
        let unchecked = self
            .releases
            .as_deref()
            .filter(|_| matches!(self.outcome, "current" | "newer-local"));
        let mut s = match self.outcome {
            "current" if unchecked.is_some() => {
                w.field("diag.update_is_current_unchecked", "version", &self.current)
            }
            "current" => w.field("diag.update_is_current", "version", &self.current),
            "available" => w.field("diag.update_is_available", "version", &self.latest),
            "newer-local" if unchecked.is_some() => w.field(
                "diag.update_is_newer_local_unchecked",
                "version",
                &self.latest,
            ),
            "newer-local" => w.s("diag.update_is_newer_local"),
            "unavailable" => w.s("diag.update_could_not_ask"),
            "running" => w.s("diag.update_running"),
            "incomplete" => w.s("diag.update_incomplete"),
            _ => w.s("diag.update_failed"),
        };
        if matches!(self.outcome, "failed" | "unavailable") && !self.detail.is_empty() {
            s.push_str("\r\n\r\n");
            s.push_str(&self.detail)
        }
        if let Some(line) = unchecked {
            let explanation = match line.strip_prefix("rate-limited ") {
                None => w.s("diag.github_try_later"),
                Some("unknown") => w.s("diag.github_rate_limited_unknown"),
                Some(n) => w.field(
                    "diag.github_rate_limited",
                    "time",
                    w.clock_time(n.parse().unwrap_or_default()),
                ),
            };
            s.push_str("\r\n\r\n");
            s.push_str(&explanation)
        }
        s
    }
}
fn held_word(out: &str, err: &str) -> Option<&'static str> {
    fn unmarked(line: &str) -> &str {
        let line = line.trim();
        line.strip_prefix("[x]")
            .or_else(|| line.strip_prefix("[!]"))
            .unwrap_or(line)
            .trim_start()
    }
    let prefix = unmarked(car_brand::product_text!(setup_held, ""));
    let word = Some(car_brand::product_text!(setup_held_word, "")).filter(|w| !w.is_empty())?;
    (!prefix.is_empty()
        && out
            .lines()
            .chain(err.lines())
            .any(|line| unmarked(line).starts_with(prefix)))
    .then_some(word)
}

pub(super) struct Repair {
    pub key: &'static str,
    pub detail: String,
    pub no_entry: bool,
}
impl Repair {
    pub fn new(key: &'static str) -> Self {
        Self {
            key,
            detail: String::new(),
            no_entry: false,
        }
    }
    pub fn parse(code: i32, out: &str, err: &str) -> Self {
        if code == 0 {
            Self::new("diag.repair_done")
        } else if code == 2 && out.contains("state: ") {
            Self::new("msg.setup_unconfirmed")
        } else if code == 1
            && super::worker::plugin_repair()
            && let Some(word) = held_word(out, err)
        {
            Self::new(word)
        } else {
            // 4 (left stopped) and 5 (started again) commit publication, but as
            // with direct setup the Dashboard keeps their diagnostic lines.
            Self {
                detail: tail(out, err),
                ..Self::new("diag.repair_failed")
            }
        }
    }
    pub fn words(&self, w: &Words<'_>) -> String {
        let mut s = w.s(self.key);
        if self.no_entry {
            s.push_str("\r\n\r\n");
            s.push_str(&w.s("diag.repair_no_entry"))
        } else if !self.detail.is_empty() {
            s.push_str("\r\n\r\n");
            s.push_str(&self.detail)
        }
        s
    }
}
