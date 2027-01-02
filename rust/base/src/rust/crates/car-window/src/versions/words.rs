use super::parse::{Catalog, Offer, Outcome, Pick, Release, releases};
use crate::{
    bridge::Answer,
    display::{Words, object, text},
};
use car_machine::json::{Map, Value};
use car_surface::wire::Reply;
use car_ui::{list::Row, theme::Token};

fn edition(w: &Words<'_>, e: &str) -> String {
    w.s(&format!("edition.{e}"))
}
impl Release {
    pub fn meaning(&self, w: &Words<'_>) -> String {
        let key = match &self.offer {
            Offer::Installed => "pick.reason.installed",
            Offer::Refused(r) => return w.s(&format!("pick.reason.{}", r.replace('-', "_"))),
            _ if self.has("edition") => "pick.note.edition",
            _ if self.has("older") && self.has("convert3") => "pick.note.convert",
            _ if self.has("older") => "pick.note.older",
            _ if self.has("latest") => "pick.note.latest",
            _ => "pick.note.newer",
        };
        w.s(key)
    }
    pub fn row(&self, w: &Words<'_>, i: usize) -> Row {
        let (kind, tone) = match self.offer {
            Offer::Installed => ("installed", Token::Accent),
            Offer::Refused(_) => ("unavailable", Token::Paused),
            _ if self.has("prerelease") => ("prerelease", Token::Warning),
            _ => ("release", Token::Success),
        };
        let mut r = Row::new(
            i.to_string(),
            vec![
                format!("v{}", self.package.version),
                w.s(&format!("pick.kind.{kind}")),
                edition(w, &self.package.edition),
                self.meaning(w),
            ],
        );
        r.quiet = matches!(self.offer, Offer::Refused(_));
        r.chip = Some(tone);
        r
    }
    pub fn confirm(
        &self,
        w: &Words<'_>,
        catalog: &Catalog,
        accounts: bool,
        observe: bool,
    ) -> String {
        let installed = &catalog.installed;
        let standard = self.package.edition == "standard";
        let s = |k| w.s(&format!("pick.confirm.{k}"));
        let mut lines = vec![
            w.field("pick.confirm.head", "version", &self.package.version)
                .replace("{edition}", &edition(w, &self.package.edition))
                .replace("{installed_edition}", &edition(w, &installed.edition))
                .replace("{installed}", &w.embed(&installed.version)),
        ];
        if self.has("prerelease") {
            lines.push(s("prerelease"))
        }
        if self.has("older") {
            lines.push(s("older"))
        }
        if self.has("convert3") {
            lines.push(s("convert"));
            if observe {
                lines.push(s("observe_only"))
            }
        }
        if self.has("edition") {
            lines.push(s(if standard {
                "to_standard"
            } else {
                "to_advanced"
            }));
            if standard && accounts && car_brand::names::IS_CODEX {
                lines.push(w.s("installer.options.saved_accounts"))
            }
        }
        if self.has("advanced-off") {
            lines.push(s("advanced_off"))
        }
        lines.push(format!(
            "{} {}",
            s("checked"),
            s(if self.has("older") {
                "kept_older"
            } else {
                "kept"
            })
        ));
        if self.way_back(installed) {
            lines.push(s("way_back"))
        }
        lines.join("\r\n\r\n")
    }
}
pub(super) fn unavailable(w: &Words<'_>, printed: &str, listing: bool) -> String {
    let mut said = w.s(if listing {
        "pick.could_not_list"
    } else {
        "pick.could_not_ask"
    });
    if let Some(why) = releases(w, printed) {
        said += if listing { "\r\n" } else { "\r\n\r\n" };
        said += &why;
    }
    said
}

pub(super) fn tail(raw: &str) -> String {
    let lines = raw.replace('\r', "");
    let mut tail: Vec<_> = lines
        .lines()
        .rev()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("state: "))
        .take(3)
        .collect();
    tail.reverse();
    let s = tail.join("\r\n");
    let mut left = 400usize;
    let mut start = s.len();
    for (i, ch) in s.char_indices().rev() {
        if ch.len_utf16() > left {
            break;
        }
        start = i;
        left -= ch.len_utf16();
    }
    s[start..].into()
}
/// InstallerWords.Outcome, for a run that did not succeed.
pub(super) fn headline(code: i32) -> &'static str {
    match code {
        car_installer::NOT_STARTED => "installer.done.not_started",
        car_installer::STILL_RUNNING => "installer.done.still_running",
        _ => "installer.done.failed",
    }
}
pub(super) fn conversion(w: &Words<'_>, counts: [u32; 5], done: bool) -> String {
    let mut said = w.s(if done {
        "pick.done_converted"
    } else {
        "pick.failed_converted"
    });
    for (n, key) in counts[1..4]
        .iter()
        .zip(["made_final", "conversations_off", "unfollowed_off"])
    {
        if *n > 0 {
            said += "\r\n";
            said += &w.field(&format!("pick.converted.{key}"), "n", n);
        }
    }
    if counts[4] == 1 {
        said += "\r\n";
        said += &w.s("pick.converted.observe_paused");
    }
    said
}
pub(super) fn failure(
    w: &Words<'_>,
    pick: &Pick,
    printed: &str,
    errors: &str,
    log: &str,
) -> String {
    match &pick.outcome {
        Outcome::Refused(reason) => w.s(match reason.as_str() {
            "busy" => "diag.repair_busy",
            "watcher-running" => "pick.refused.watcher_running",
            "state" => "pick.refused.state",
            "unreadable" => "diag.update_incomplete",
            _ => "pick.refused.changed",
        }),
        Outcome::Unavailable => unavailable(w, printed, false),
        Outcome::Running => w.s("diag.update_running"),
        Outcome::Incomplete => w.s("diag.update_incomplete"),
        _ => {
            let mut lines = vec![w.s("pick.failed")];
            if let Some(counts) = pick.converted {
                lines.push(conversion(w, counts, false))
            }
            let mut why = tail(&format!("{printed}\n{errors}"));
            if why.is_empty() {
                why = tail(log)
            }
            if why.is_empty() {
                why = w.field(headline(pick.code), "code", pick.code)
            }
            lines.push(why);
            lines.join("\r\n\r\n")
        }
    }
}

pub(super) fn watcher(status: &Map) -> Option<(String, String)> {
    let m = object(status, "watcher")?;
    let id = |k: &str| match m.get(k)? {
        Value::Float(f) => Some(f.to_string()),
        Value::Int(n) => Some(n.as_i64()?.to_string()),
        _ => text(m, k).map(str::to_owned),
    };
    Some((id("pid")?, id("started_at")?))
}
pub(crate) struct After {
    pub before: Option<(String, String)>,
    pub version: String,
    pub converted: Option<[u32; 5]>,
}
impl After {
    pub fn said(self, w: &Words<'_>, a: &Answer) -> String {
        let now = match a {
            Ok(Reply::Ok(m)) => object(m, "status").and_then(watcher),
            _ => None,
        };
        let key = if now.is_none() {
            "diag.update_watcher_unknown"
        } else if now == self.before {
            "pick.watcher_same"
        } else {
            "pick.watcher_restarted"
        };
        let v = |k| w.field(k, "version", &self.version);
        let mut lines = vec![v("diag.update_done"), v(key)];
        if let Some(c) = self.converted {
            lines.push(conversion(w, c, true))
        }
        lines.push(v("pick.reopen"));
        lines.join("\r\n\r\n")
    }
}

#[cfg(test)]
#[test]
fn list_and_pick_explain_the_same_limit_after_their_own_words() {
    let mut data = crate::data::Data::new();
    data.now = 1800000000.;
    data.still_shift = Some(0.);
    let w = Words {
        locale: "en",
        data: &data,
    };
    for (listing, printed, expected) in [
        (
            true,
            "releases: rate-limited 1760000000",
            "GitHub could not be asked for the list of releases just now. Nothing was changed.\r\nGitHub refused because this network has used up its limit of requests to GitHub for now (a VPN or a shared connection often does). The limit resets at 2025-10-09 08:53; try again after that.",
        ),
        (
            true,
            "releases: unread",
            "GitHub could not be asked for the list of releases just now. Nothing was changed.\r\nTry again later.",
        ),
        (
            true,
            "",
            "GitHub could not be asked for the list of releases just now. Nothing was changed.",
        ),
        (
            false,
            "releases: rate-limited unknown",
            "GitHub could not be asked just now, so nothing was installed and nothing was changed.\r\n\r\nGitHub refused because this network has used up its limit of requests to GitHub for now (a VPN or a shared connection often does). The limit resets within an hour; try again after that.",
        ),
        (
            false,
            "",
            "GitHub could not be asked just now, so nothing was installed and nothing was changed.",
        ),
    ] {
        assert_eq!(unavailable(&w, printed, listing), expected);
    }
}

fn show_advanced(cat: &Catalog) -> bool {
    car_brand::names::IS_CODEX
        || cat
            .rows
            .iter()
            .any(|r| r.offered() && r.package.edition == "advanced")
}

pub(super) fn notes(w: &Words<'_>, cat: &Catalog) -> String {
    car_brand::product_text!(pick_notes, "floor advanced_since")
        .split_whitespace()
        .filter_map(|name| match name {
            "floor" => Some(w.field("pick.floor", "version", &cat.floor)),
            "advanced_since" if show_advanced(cat) => {
                Some(w.field("pick.advanced_since", "version", &cat.since))
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\r\n")
}

#[test]
fn card_boundary_picker_notes() {
    let mut cat = Catalog {
        installed: super::parse::Package {
            version: "1.2.3".into(),
            edition: "standard".into(),
        },
        floor: "1.2.0".into(),
        since: "1.2.1".into(),
        rows: vec![],
    };
    let data = crate::data::Data::new();
    let w = Words {
        locale: "en",
        data: &data,
    };
    let actual = notes(&w, &cat);
    assert_eq!(show_advanced(&cat), car_brand::names::IS_CODEX);
    cat.rows.push(super::parse::Release {
        package: super::parse::Package {
            version: cat.since.clone(),
            edition: "advanced".into(),
        },
        offer: super::parse::Offer::Offered(vec![]),
    });
    assert!(show_advanced(&cat));
    if matches!(
        car_brand::product_text!(pick_notes, "floor advanced_since"),
        "floor advanced_since"
    ) {
        if !car_brand::names::IS_CODEX {
            assert_eq!(actual, w.field("pick.floor", "version", &cat.floor));
            return;
        }
        assert_eq!(
            actual,
            format!(
                "{}\r\n{}",
                w.field("pick.floor", "version", &cat.floor),
                w.field("pick.advanced_since", "version", &cat.since)
            )
        );
    } else if matches!(
        car_brand::product_text!(pick_notes, "floor advanced_since"),
        "none"
    ) {
        assert!(actual.is_empty());
    }
}
