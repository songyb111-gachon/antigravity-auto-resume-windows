//! The bootstrap owns policy. Nothing from a partial or inconsistent listing
//! can become an argument. The pick must name the very pair we confirmed.
use crate::display::Words;
use std::collections::HashSet;

const RETURN_SINCE: &str = "0.6.11-beta.2";

pub(super) fn version(s: &str) -> Option<[u32; 5]> {
    let decimal = |v: &str, n| {
        if v.is_empty()
            || v.len() > n
            || (v.len() > 1 && v.starts_with('0'))
            || !v.bytes().all(|x| x.is_ascii_digit())
        {
            return None;
        }
        v.parse::<u32>().ok()
    };
    let (base, stage, number) = if let Some((base, tail)) = s.split_once('-') {
        let (stage, n) = if let Some((stage, num)) = tail.split_once('.') {
            (stage, decimal(num, 3).filter(|x| *x >= 2)?)
        } else {
            (tail, 1)
        };
        (
            base,
            match stage {
                "alpha" => 0,
                "beta" => 1,
                _ => return None,
            },
            n,
        )
    } else {
        (s, 2, 0)
    };
    let [a, b, c] = parts(base, '.')?;
    Some([
        decimal(a, 6)?,
        decimal(b, 6)?,
        decimal(c, 6)?,
        stage,
        number,
    ])
}
fn parts<const N: usize>(s: &str, sep: char) -> Option<[&str; N]> {
    s.split(sep).take(N + 1).collect::<Vec<_>>().try_into().ok()
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Package {
    pub version: String,
    pub edition: String,
}
impl Package {
    fn new(v: &str, e: &str) -> Option<Self> {
        version(v)?;
        matches!(e, "standard" | "advanced").then(|| Self {
            version: v.into(),
            edition: e.into(),
        })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Offer {
    Installed,
    Refused(String),
    Offered(Vec<String>),
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Release {
    pub package: Package,
    pub offer: Offer,
}
impl Release {
    pub fn offered(&self) -> bool {
        matches!(self.offer, Offer::Offered(_))
    }
    pub fn has(&self, word: &str) -> bool {
        matches!(&self.offer,Offer::Offered(words) if words.iter().any(|v|v==word))
    }
    pub fn way_back(&self, installed: &Package) -> bool {
        self.has("older")
            && !self.has("edition")
            && (!installed.version.contains('-')
                || version(&self.package.version) >= version(RETURN_SINCE))
    }
    pub fn deletion(&self, accounts: bool) -> bool {
        accounts
            && self.has("edition")
            && self.package.edition == "standard"
            && version(&self.package.version) >= version(car_installer::DELETE_SINCE)
    }
    pub fn flags(&self, delete: bool) -> Option<Vec<String>> {
        if !self.offered() {
            return None;
        }
        let Package {
            version: v,
            edition: e,
        } = Package::new(&self.package.version, &self.package.edition)?;
        let mut args = vec![
            "-Pick".into(),
            v,
            "-Edition".into(),
            if e == "advanced" {
                "Advanced"
            } else {
                "Standard"
            }
            .into(),
        ];
        if self.has("older") || self.has("edition") {
            args.push("-Force".into())
        }
        if self.deletion(delete) {
            args.push("-DeleteSavedAccounts".into())
        }
        Some(args)
    }
}
#[derive(Debug)]
pub(super) struct Catalog {
    pub installed: Package,
    pub floor: String,
    pub since: String,
    pub rows: Vec<Release>,
}
#[derive(Debug, PartialEq)]
pub(super) enum Failure {
    Unavailable,
    Unreadable,
}
const REASONS: [&str; 6] = [
    "no-archive",
    "no-checksum",
    "edition-first",
    "managed-policy",
    "older-prerelease",
    "not-offered",
];
const REFUSALS: [&str; 8] = [
    "installed",
    "unreadable",
    "needs-force",
    "force-not-needed",
    "changed",
    "busy",
    "watcher-running",
    "state",
];
fn word(s: &str) -> bool {
    matches!(
        s,
        "newer"
            | "older"
            | "same"
            | "release"
            | "prerelease"
            | "kept"
            | "convert3"
            | "latest"
            | "edition"
            | "advanced-off"
    )
}
fn words(detail: &str, p: &Package, other: bool) -> Option<Offer> {
    let mut set = HashSet::new();
    for s in detail.split(',') {
        if !word(s) || !set.insert(s) {
            return None;
        }
    }
    let one = |group: &[&str]| group.iter().filter(|&&v| set.contains(v)).count() == 1;
    if !one(&["newer", "older", "same"])
        || !one(&["release", "prerelease"])
        || !one(&["kept", "convert3"])
        || set.contains("prerelease") != p.version.contains('-')
        || set.contains("latest") && set.contains("prerelease")
        || set.contains("edition") != other
        || set.contains("same") && !other
        || set.contains("advanced-off") && p.edition != "advanced"
    {
        return None;
    }
    Some(Offer::Offered(
        detail.split(',').map(str::to_owned).collect(),
    ))
}
pub(super) fn listing(printed: &str, code: i32) -> Result<Catalog, Failure> {
    use Failure::*;
    let clean = printed.replace('\r', "");
    let mut end = None;
    let mut rows = vec![];
    for line in clean.lines().map(str::trim) {
        if let Some(s) = line.strip_prefix("version: ") {
            if end.is_some() {
                return Err(Unreadable);
            }
            rows.push(parts::<4>(s, ' ').ok_or(Unreadable)?);
        } else if line.starts_with("versions:") && end.replace(line).is_some() {
            return Err(Unreadable);
        }
    }
    if end == Some("versions: unavailable") && code == 12 && rows.is_empty() {
        return Err(Unavailable);
    }
    let last = end
        .and_then(|s| s.strip_prefix("versions: listed "))
        .ok_or(Unreadable)?;
    let [v, e, latest, floor, since] = parts(last, ' ').ok_or(Unreadable)?;
    if code != 0 || latest != "-" && version(latest).is_none() {
        return Err(Unreadable);
    }
    let installed = Package::new(v, e).ok_or(Unreadable)?;
    let untag = |s: &str| {
        s.strip_prefix('v')
            .filter(|v| version(v).is_some())
            .map(str::to_owned)
            .ok_or(Unreadable)
    };
    let mut catalog = Catalog {
        installed,
        floor: untag(floor)?,
        since: untag(since)?,
        rows: vec![],
    };
    let mut seen = HashSet::new();
    for [v, e, state, detail] in rows {
        let package = Package::new(v, e).ok_or(Unreadable)?;
        if !seen.insert((v, e)) {
            return Err(Unreadable);
        }
        let offer = match state {
            "installed" if detail == "-" && package == catalog.installed => Offer::Installed,
            "refused" if REASONS.contains(&detail) => Offer::Refused(detail.into()),
            "offered" => {
                words(detail, &package, e != catalog.installed.edition).ok_or(Unreadable)?
            }
            _ => return Err(Unreadable),
        };
        catalog.rows.push(Release { package, offer });
    }
    Ok(catalog)
}

#[derive(Debug, PartialEq)]
pub(super) enum Outcome {
    Installed,
    Handover,
    Unfinished(i32),
    Refused(String),
    Unavailable,
    Failed,
    Running,
    Incomplete,
}
#[derive(Debug)]
pub(super) struct Pick {
    pub outcome: Outcome,
    pub code: i32,
    pub converted: Option<[u32; 5]>,
}
fn counts(s: &str) -> Option<[u32; 5]> {
    let mut counts = [0; 5];
    for (n, v) in counts.iter_mut().zip(parts::<5>(s, ' ')?) {
        if v.len() > 9 || !v.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = v.parse().ok()?;
    }
    (counts[4] <= 1).then_some(counts)
}
fn handover(s: &str) -> Outcome {
    if s == "0" {
        return Outcome::Handover;
    }
    Outcome::Unfinished(match s.parse::<i32>() {
        Ok(n) if n != i32::MIN && !(-4..=0).contains(&n) => n,
        _ => 1,
    })
}
pub(super) fn pick(printed: &str, code: i32, expected: &Package) -> Pick {
    use Outcome::*;
    let clean = printed.replace('\r', "");
    let mut offered = false;
    let mut bad = false;
    let mut converted = None;
    let mut end = None;
    for line in clean
        .lines()
        .filter_map(|s| s.trim().strip_prefix("pick: "))
    {
        if let Some(detail) = line.strip_prefix("offered ") {
            bad |= offered || end.is_some() || !detail.split(',').all(word);
            offered = true;
        } else if let Some(s) = line.strip_prefix("state converted ") {
            let got = counts(s);
            bad |= got.is_none() || converted.is_some() || !offered || end.is_some();
            converted = converted.or(got);
        } else {
            bad |= end.replace(line).is_some();
        }
    }
    let outcome = if bad {
        Failed
    } else {
        let matches = |v: &str, e: &str| Package::new(v, e).as_ref() == Some(expected);
        match end
            .unwrap_or_default()
            .split(' ')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["handover", v, e, c]
                if code == 17 && offered && converted.is_none() && matches(v, e) =>
            {
                handover(c)
            }
            ["unavailable"] if code == 12 && !offered && converted.is_none() => Unavailable,
            ["refused", reason]
                if code == 15 && converted.is_none() && REFUSALS.contains(reason) =>
            {
                Refused((*reason).into())
            }
            ["installed", v, e] if code == 0 && offered && matches(v, e) => Installed,
            _ => Failed,
        }
    };
    let code = match outcome {
        Handover => -4,
        Unfinished(n) => n,
        Installed => 0,
        _ if code == 0 => 1,
        _ => code,
    };
    Pick {
        outcome,
        code,
        converted,
    }
}
pub(super) fn releases(w: &Words<'_>, printed: &str) -> Option<String> {
    let clean = printed.replace('\r', "");
    let reason = clean
        .lines()
        .rev()
        .find_map(|s| s.trim().strip_prefix("releases: "))?;
    Some(match reason {
        "unread" => w.s("diag.github_try_later"),
        "rate-limited unknown" => w.s("diag.github_rate_limited_unknown"),
        other => {
            let n = other.strip_prefix("rate-limited ")?;
            if !(9..=11).contains(&n.len()) || !n.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            w.field(
                "diag.github_rate_limited",
                "time",
                w.clock_time(n.parse().ok()?),
            )
        }
    })
}

#[cfg(all(test, not(car_product_file)))]
mod dialog_cases {
    use super::*;
    use crate::display::items;
    use car_machine::json::{self, Value};

    fn cases(key: &str) -> Vec<Vec<Value>> {
        let data = json::from_slice(include_bytes!(
            "../../../../../../tests/data/version_dialog.json"
        ))
        .unwrap()
        .into_object()
        .unwrap();
        let cases = items(&data, key);
        assert!(!cases.is_empty());
        cases
            .iter()
            .map(|v| v.clone().into_array().unwrap())
            .collect()
    }

    fn string(value: &Value) -> &str {
        let Value::Str(s) = value else {
            panic!("{value:?}")
        };
        s.as_str().unwrap()
    }

    fn code(value: &Value) -> i32 {
        let Value::Int(i) = value else {
            panic!("{value:?}")
        };
        i.as_i64().unwrap().try_into().unwrap()
    }

    #[test]
    fn listings_are_read_in_full_or_rejected() {
        for case in cases("listings") {
            let [name, printed, exit, state, rows, listed] = case.as_slice() else {
                panic!()
            };
            let result = listing(string(printed), code(exit));
            let cat = match string(state) {
                "unavailable" => {
                    assert_eq!(result.unwrap_err(), Failure::Unavailable, "{name:?}");
                    continue;
                }
                "unreadable" => {
                    assert_eq!(result.unwrap_err(), Failure::Unreadable, "{name:?}");
                    continue;
                }
                "listed" => result.unwrap(),
                _ => panic!("{name:?}"),
            };
            let [v, e, latest, floor, since] = parts(string(listed), ' ').unwrap();
            assert_eq!(cat.installed, Package::new(v, e).unwrap());
            assert_eq!((cat.floor.as_str(), cat.since.as_str()), (floor, since));
            assert!(string(printed).contains(&format!("listed {v} {e} {latest} ")));
            let Value::Array(expected) = rows else {
                panic!()
            };
            assert_eq!(cat.rows.len(), expected.len());
            for (row, raw) in cat.rows.iter().zip(expected) {
                let [v, e, status, detail] = parts(string(raw), ' ').unwrap();
                assert_eq!(row.package, Package::new(v, e).unwrap());
                match &row.offer {
                    Offer::Installed => assert_eq!((status, detail), ("installed", "-")),
                    Offer::Refused(why) => assert_eq!((status, detail), ("refused", why.as_str())),
                    Offer::Offered(words) => {
                        assert_eq!((status, detail), ("offered", words.join(",").as_str()))
                    }
                }
                assert_eq!(row.flags(false).is_some(), status == "offered");
            }
        }
    }

    #[test]
    fn only_the_named_package_and_recognised_answers_count() {
        for case in cases("picks") {
            let [name, printed, exit, outcome, reason, counts, installed] = case.as_slice() else {
                panic!()
            };
            let expected = match installed {
                Value::Null => "0.6.13 standard",
                _ => string(installed),
            };
            let [v, e] = parts(expected, ' ').unwrap();
            let got = pick(string(printed), code(exit), &Package::new(v, e).unwrap());
            let wanted = match string(outcome) {
                "installed" => Outcome::Installed,
                "unavailable" => Outcome::Unavailable,
                "refused" => Outcome::Refused(string(reason).into()),
                "failed" => Outcome::Failed,
                _ => panic!("{name:?}"),
            };
            assert_eq!(got.outcome, wanted, "{name:?}");
            let expected = match counts {
                Value::Null => None,
                Value::Array(xs) => Some(
                    xs.iter()
                        .map(|x| u32::try_from(code(x)).unwrap())
                        .collect::<Vec<_>>()
                        .try_into()
                        .unwrap(),
                ),
                _ => panic!("{name:?}"),
            };
            assert_eq!(got.converted, expected, "{name:?}");
        }
    }

    #[test]
    fn versions_and_return_paths_follow_the_release_rules() {
        for case in cases("versions") {
            assert_eq!(
                Value::Bool(version(string(&case[0])).is_some()),
                case[1],
                "{case:?}"
            );
        }
        for case in cases("return") {
            let [name, row, current, said] = case.as_slice() else {
                panic!()
            };
            let [v, e, _, detail] = parts(string(row), ' ').unwrap();
            let package = Package::new(v, e).unwrap();
            let other = detail.split(',').any(|word| word == "edition");
            let offer = words(detail, &package, other).unwrap();
            let row = Release { package, offer };
            let from = Package::new(
                string(current),
                if other == (e == "standard") {
                    "advanced"
                } else {
                    "standard"
                },
            )
            .unwrap();
            assert_eq!(Value::Bool(row.way_back(&from)), *said, "{name:?}");
            let flags = row.flags(false).unwrap();
            assert_eq!(
                flags.iter().any(|s| s == "-Force"),
                other || detail.split(',').any(|s| s == "older"),
                "{name:?}"
            );
        }
    }
}
