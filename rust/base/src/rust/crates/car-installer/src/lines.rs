//! Protocol lines shared by setup and the Dashboard. No path parsed from
//! output is authority to run a program.
pub const FAILED: &str = "[!]  The desktop shortcut could not be changed";
pub const TAKEN: &str = "[!]  Another shortcut with the same name is on the Desktop";
pub const END: &str = car_brand::names::SETUP_END;

pub fn blocked_file(line: &str) -> Option<&str> {
    let rest = line
        .strip_prefix("[x]  A security program on this PC")?
        .split_once("stopped or removed ")?
        .1;
    let lower = rest.to_ascii_lowercase();
    let at = [".exe", ".dll"]
        .iter()
        .filter_map(|e| lower.find(e))
        .min()?;
    (at > 0).then_some(&rest[..at + 4])
}
pub fn handed_folder(line: &str) -> Option<&str> {
    let line = line.strip_prefix("setup: start ")?;
    if !line.as_bytes().first()?.is_ascii_alphabetic() || !line.get(1..)?.starts_with(":\\") {
        return None;
    }
    let (path, _) = line.split_once(".exe -Handover ")?;
    let (folder, file) = path.rsplit_once("\\unpacked\\")?;
    let (base, token) = folder.rsplit_once(car_brand::names::SETUP_PREFIX)?;
    if base.len() <= 3
        || file.is_empty()
        || file.contains(':')
        || token.len() != 32
        || !token
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return None;
    }
    path.get(..folder.len() + "\\unpacked".len())
}
pub fn refusal(program: &str, error: i32, installed: bool) -> [String; 4] {
    let name = program.rsplit(['\\', '/']).next().unwrap_or_default();
    let why = match error {
        225 | 226 => format!(
            "A security program on this PC stopped or removed {name} (Windows error {error})."
        ),
        1260 | 4551 => format!(
            "A security program on this PC, or a policy set on it, stopped or removed {name} (Windows error {error})."
        ),
        _ => {
            let reason = match error {
                2 | 3 => "the file was there and is gone.".into(),
                5 => "Windows did not allow it to start (access denied).".into(),
                0 => "Windows could not start it.".into(),
                _ => format!("Windows could not start it (error {error})."),
            };
            format!("A security program on this PC may have stopped or removed {name}: {reason}")
        }
    };
    [
        format!("  [x]  {why}"),
        if installed{"       Nothing was changed: the version installed here is as it was and goes on."}else{"       Nothing was installed or changed."}.into(),
        "       Nothing we build is signed, which some security programs take as a reason to stop it. Read more under".into(),
        concat!("       \"Code signing\" in docs/VERIFY.md: ", car_brand::product_text!(project), "/blob/main/docs/VERIFY.md#code-signing").into(),
    ]
}
/// Windows' own sentence for `error`, as .NET's Win32Exception.Message says it: without Rust's number after it, and
/// without its final stop.
pub fn windows(error: &std::io::Error) -> String {
    let text = error.to_string();
    match error.raw_os_error() {
        Some(code) => text
            .strip_suffix(&format!(" (os error {code})"))
            .unwrap_or(&text)
            .trim_end_matches(|c: char| c <= ' ' || c == '.')
            .to_owned(),
        None => text,
    }
}
pub fn handover_line(from: &str, version: &str, code: i32) -> String {
    fn word(s: &str) -> &str {
        if s.is_empty() { "-" } else { s }
    }
    format!("update: handover {} {} {code}", word(from), word(version))
}

pub fn relay(
    lines: impl IntoIterator<Item = std::io::Result<String>>,
    mut hear: impl FnMut(&str),
) -> i32 {
    for line in lines.into_iter().map_while(Result::ok) {
        if let Some(code) = line.strip_prefix(END) {
            return code.trim().parse().unwrap_or(1);
        }
        hear(&line)
    }
    1
}
#[derive(Default, Debug, Clone)]
pub struct Notices {
    pub(crate) held: bool,
    pub(crate) without: bool,
    pub unconfirmed: bool,
    pub previous_running: bool,
    pub left_stopped: bool,
    pub started_again: bool,
    pub plugin_left: bool,
    pub reopened: bool,
    pub desktop_failed: bool,
    pub desktop_taken: bool,
    pub blocked: Option<String>,
    pub handed_to: Option<String>,
}
impl Notices {
    pub fn read(&mut self, s: &str) {
        let s = s.trim();
        self.unconfirmed |= s.starts_with("The watcher could not be confirmed running");
        self.previous_running |=
            s.starts_with("The previous version of the watcher was asked to stop");
        self.left_stopped |= s.starts_with("The watcher was not running before this ");
        self.started_again |= s.starts_with("The watcher had ended unexpectedly before this ");
        self.plugin_left |= s.starts_with("[!]  Codex did not answer within ");
        self.reopened |= s.starts_with("[ok] The Dashboard was opened again on the new version");
        self.desktop_failed |= s.starts_with(FAILED);
        self.desktop_taken |= s.starts_with(TAKEN);
        if self.blocked.is_none() {
            self.blocked = blocked_file(s).map(str::to_owned)
        }
        if self.handed_to.is_none() {
            self.handed_to = handed_folder(s).map(str::to_owned)
        }
    }
}

/// A failed handover may also return an ordinary failure code.
pub(crate) fn handover_result(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("pick: handover ") || line.starts_with("update: handover ")
}
