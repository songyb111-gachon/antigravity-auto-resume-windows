//! `compatdata.py`: the advanced edition's compatibility data - the maintainer's measurement verdicts for each Codex engine,
//! published between releases - read whole or not at all, and laid over this build's table by the five trust rules
//! (seat S7.2c).
//!
//! 1. a fail in this build's own table (`measured::MEASURED`) always wins: data never turns it into a pass;
//! 2. only the entry for the EXACT engine in force counts;
//! 3. a data fail on that engine narrows;
//! 4. a data pass on that engine stands in only where this build has no verdict for that engine;
//! 5. a document that is expired, malformed in any part, meant for a newer product, or older than what is in force is
//!    ignored whole, and the table alone stands - except (O1, the maintainer's answer of 2026-11-28, an intended difference
//!    from v0.6.26, as the standard data's G6) that an EXPIRED document keeps its FAIL verdicts for the exact engine
//!    until a fresh document with a higher sequence is in force; only its PASS verdicts lapse ([`lapsed`]).
//!
//! v0.6.27 beta.2 (seat nu-b, NO-UPKEEP-PLAN NU7; DECISIONS.md "The no-upkeep plan's questions" Q4, an intended
//! difference from v0.6.26): the data is no longer renewed on a schedule, so its expiry is a LABEL, not a refusal. Where
//! the caller keeps old documents (`keep_old`: the product's `SystemEdges`, never a reference world), a valid download
//! with a higher sequence that has already expired is adopted as an OLD document while the adopted one is not fresh
//! ([`adopt_beta`]) - O1 then keeps its FAILs for the engine in force and lets its PASSes lapse - and Diagnostics names
//! it `old` ([`old_label`]). What carries the engine in force past a lapsed PASS is this PC's own evidence
//! (`engine::localproof`), never the old document.
//!
//! [`table_for`] is the one seam `arming` reads (`seam::Edges::table_for`); [`in_force`] and [`adopt`] judge the file the
//! bootstrap downloads (`config/compat-advanced.download.json`) and adopt it into `config/compat-advanced.json`. The
//! product's own version (`codex_auto_resume.__version__`, the tag's `this_product()`) is handed in by the caller, never
//! read here. The reference's `_SEEN` keeps parsed documents by their bytes' digest: a memo whose answers are those of a
//! fresh parse, so it is not kept here.

use std::path::{Path, PathBuf};

use car_machine::compat::decode;
use car_machine::compat::model::parse_version;
use car_machine::json::{Map, Options, Str, Value, to_string};
use car_machine::pytext::{decimal_value, strip};

use crate::measured::Table;
use crate::pytime::timegm;
use crate::vocabulary::{Measurement, Verdict, parse};

pub const FORMAT: &str = car_config::names::ADVANCED_FORMAT;
pub const REPOSITORY_PATH: &str = car_config::names::APP_COMPAT_PATH;
pub const DOWNLOAD: &str = car_config::names::COMPAT_DOWNLOAD;
pub const ADOPTED: &str = car_config::names::COMPAT_ADV;
pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_ENGINES: usize = 64;
pub const MAX_MEASUREMENTS: usize = 128;
pub const TOP_KEYS: [&str; 6] = [
    "format",
    "sequence",
    "published_at",
    "expires_at",
    "min_product",
    "engines",
];
pub const EDITION_KEY: &str = "_edition";
pub const EDITION_MARK: &str =
    "ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.";
pub const ENGINE_KEYS: [&str; 2] = ["version", "measurements"];
pub const ENTRY_KEYS: [&str; 3] = ["verdict", "recorded_at", "evidence"];
pub const EVIDENCE: &str = "docs/evidence/advanced/%s/measurement-%s.json";

/// `this_product()`'s tuple: MAJOR, MINOR, PATCH.
pub type Product = (i64, i64, i64);

/// `Refused`: a document that is not read at all, with one closed code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused(pub &'static str);

/// One engine's verdicts in a document: `{Measurement: (Verdict, recorded_at)}` in the document's order.
pub type Verdicts = Vec<(Measurement, (Verdict, f64))>;

/// A validated document: `{"sequence", "published_at", "expires_at", "engines": {version: {Measurement: (Verdict,
/// recorded_at)}}}`.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub sequence: i64,
    pub published_at: f64,
    pub expires_at: f64,
    /// `{version: verdicts}` in the document's order; the version as the document wrote it.
    pub engines: Vec<(Str, Verdicts)>,
}

impl Document {
    /// `document["engines"].get(engine, {})`.
    pub fn engine(&self, engine: &str) -> Option<&Verdicts> {
        self.engines
            .iter()
            .find(|(version, _)| version.as_bytes() == engine.as_bytes())
            .map(|(_, found)| found)
    }
}

/// `slug(version)`: the folder an engine's frozen records are kept in (`codex-cli 0.165.0` is `codex-cli-0.165.0`).
pub fn slug(version: &str) -> String {
    version.replace(' ', "-")
}

/// `evidence_path(version, measurement)`.
pub fn evidence_path(version: &str, measurement: &str) -> String {
    format!(
        "docs/evidence/advanced/{}/measurement-{measurement}.json",
        slug(version)
    )
}

/// `evidence_path` over a version that may hold half a surrogate pair (the document's own text, byte for byte).
fn evidence_bytes(version: &Str, measurement: &str) -> Vec<u8> {
    let mut made = b"docs/evidence/advanced/".to_vec();
    made.extend(
        version
            .as_bytes()
            .iter()
            .map(|byte| if *byte == b' ' { b'-' } else { *byte }),
    );
    made.extend_from_slice(b"/measurement-");
    made.extend_from_slice(measurement.as_bytes());
    made.extend_from_slice(b".json");
    made
}

/// `pattern.fullmatch(text)` of `\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ` (`seconds`) or `\d{4}-\d\d-\d\dT\d\d:\d\dZ`, `\d` a Unicode digit.
fn shaped(text: &str, seconds: bool) -> bool {
    let shape = if seconds {
        "dddd-dd-ddTdd:dd:ddZ"
    } else {
        "dddd-dd-ddTdd:ddZ"
    };
    let chars: Vec<char> = text.chars().collect();
    chars.len() == shape.len()
        && shape.chars().zip(&chars).all(|(want, c)| {
            if want == 'd' {
                decimal_value(*c).is_some()
            } else {
                *c == want
            }
        })
}

/// `_moment(text, pattern, form)`.
fn moment(value: &Value, seconds: bool) -> Result<f64, Refused> {
    let Value::Str(text) = value else {
        return Err(Refused("invalid_time"));
    };
    let Some(text) = text.as_str().filter(|text| shaped(text, seconds)) else {
        return Err(Refused("invalid_time"));
    };
    let form = if seconds {
        "%Y-%m-%dT%H:%M:%SZ"
    } else {
        "%Y-%m-%dT%H:%MZ"
    };
    timegm(text, form)
        .map(|at| at as f64)
        .ok_or(Refused("invalid_time"))
}

/// `PRODUCT.fullmatch(text)` of `(\d{1,6})\.(\d{1,6})\.(\d{1,6})` (where `_product`'s `match` reads the same groups).
fn product_of(text: &str) -> Option<Product> {
    let mut groups = text.split('.');
    let mut take = || -> Option<i64> {
        let group: Vec<char> = groups.next()?.chars().collect();
        if group.is_empty() || group.len() > 6 {
            return None;
        }
        group.iter().try_fold(0i64, |sum, c| {
            decimal_value(*c).map(|digit| sum * 10 + i64::from(digit))
        })
    };
    let found = (take()?, take()?, take()?);
    groups.next().is_none().then_some(found)
}

/// `this_product()` of the product's own version text (`codex_auto_resume.__version__`): `_product`, a `match` at its
/// start, so `0.6.27-alpha` reads `(0, 6, 27)`.
pub fn this_product(version: &str) -> Option<Product> {
    // The longest prefix that is three groups: the third takes as many digits (at most six) as follow.
    let chars: Vec<char> = version.chars().collect();
    let mut at = 0;
    let mut numbers = Vec::new();
    for group in 0..3 {
        let start = at;
        while at < chars.len() && at - start < 6 && decimal_value(chars[at]).is_some() {
            at += 1;
        }
        if at == start {
            return None;
        }
        numbers.push(chars[start..at].iter().fold(0i64, |sum, c| {
            sum * 10 + i64::from(decimal_value(*c).unwrap_or(0))
        }));
        if group < 2 {
            if chars.get(at) != Some(&'.') {
                return None;
            }
            at += 1;
        }
    }
    Some((numbers[0], numbers[1], numbers[2]))
}

/// `set(mapping) == keys`.
fn keys_are(map: &Map, keys: &[&str]) -> bool {
    map.len() == keys.len() && keys.iter().all(|key| map.contains_key(*key))
}

/// `ID.fullmatch(name)`: `m[a-z0-9]{1,15}`.
fn is_id(name: &str) -> bool {
    let bytes = name.as_bytes();
    (2..=16).contains(&bytes.len())
        && bytes[0] == b'm'
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// `validate(raw, product=product)`: a document's bytes, judged whole. `product` is what the caller's `this_product()`
/// gave where none was handed in (`None`: the product's version could not be read, and every document is too new).
pub fn validate(raw: &[u8], product: Option<Product>) -> Result<Document, Refused> {
    let document = decode(raw, MAX_BYTES).map_err(|error| Refused(error.code))?;
    let document = document.into_object().map_err(|_| Refused("keys"))?;
    let has_mark = document.contains_key(EDITION_KEY);
    let others = document.len() - usize::from(has_mark);
    if others != TOP_KEYS.len() || !TOP_KEYS.iter().all(|key| document.contains_key(*key)) {
        return Err(Refused("keys"));
    }
    if has_mark
        && !matches!(&document[EDITION_KEY], Value::Str(mark) if mark.as_bytes() == EDITION_MARK.as_bytes())
    {
        return Err(Refused("keys"));
    }
    if !matches!(&document["format"], Value::Str(format) if format.as_bytes() == FORMAT.as_bytes())
    {
        return Err(Refused("unknown_format"));
    }
    let sequence = match &document["sequence"] {
        Value::Int(number) => number.as_i64().filter(|n| (1..=2_147_483_647).contains(n)),
        _ => None,
    }
    .ok_or(Refused("invalid_sequence"))?;
    let published = moment(&document["published_at"], true)?;
    let expires = moment(&document["expires_at"], true)?;
    if expires <= published {
        return Err(Refused("invalid_time"));
    }
    let minimum = match &document["min_product"] {
        Value::Str(text) => text.as_str().and_then(product_of),
        _ => None,
    }
    .ok_or(Refused("invalid_product"))?;
    match product {
        Some(product) if minimum <= product => {}
        _ => return Err(Refused("newer_product")),
    }
    let Value::Array(engines_in) = &document["engines"] else {
        return Err(Refused("invalid_engines"));
    };
    if engines_in.len() > MAX_ENGINES {
        return Err(Refused("invalid_engines"));
    }
    let mut engines: Vec<(Str, Verdicts)> = Vec::new();
    for engine in engines_in {
        let Value::Object(engine) = engine else {
            return Err(Refused("invalid_engine"));
        };
        if !keys_are(engine, &ENGINE_KEYS) {
            return Err(Refused("invalid_engine"));
        }
        let version = match &engine["version"] {
            Value::Str(version) => version,
            _ => return Err(Refused("invalid_version")),
        };
        let shaped_version = parse_version(&engine["version"]).is_some()
            && version.as_str().is_some_and(|text| {
                strip(text) == text
                    && text.starts_with(car_config::names::APP_CLI)
                    && text.chars().count() <= 60
            });
        if !shaped_version {
            return Err(Refused("invalid_version"));
        }
        if engines.iter().any(|(seen, _)| seen == version) {
            return Err(Refused("duplicate_engine"));
        }
        let Value::Object(measurements) = &engine["measurements"] else {
            return Err(Refused("invalid_measurements"));
        };
        if measurements.len() > MAX_MEASUREMENTS {
            return Err(Refused("invalid_measurements"));
        }
        let mut found: Verdicts = Vec::new();
        for (name, entry) in measurements {
            let Some(name) = name.as_str().filter(|name| is_id(name)) else {
                return Err(Refused("invalid_measurement"));
            };
            let Value::Object(entry) = entry else {
                return Err(Refused("invalid_entry"));
            };
            if !keys_are(entry, &ENTRY_KEYS) {
                return Err(Refused("invalid_entry"));
            }
            let verdict = match &entry["verdict"] {
                Value::Str(word) if word.as_bytes() == b"pass" => Verdict::Pass,
                Value::Str(word) if word.as_bytes() == b"fail" => Verdict::Fail,
                _ => return Err(Refused("invalid_verdict")),
            };
            let recorded = moment(&entry["recorded_at"], false)?;
            if recorded > published {
                return Err(Refused("invalid_time"));
            }
            let evidence_matches = matches!(&entry["evidence"], Value::Str(evidence) if evidence.as_bytes() == evidence_bytes(version, name).as_slice());
            if !evidence_matches {
                return Err(Refused("invalid_evidence"));
            }
            if let Some(measurement) = parse::<Measurement>(name) {
                match found.iter_mut().find(|(seen, _)| *seen == measurement) {
                    Some(slot) => slot.1 = (verdict, recorded),
                    None => found.push((measurement, (verdict, recorded))),
                }
            }
        }
        engines.push((version.clone(), found));
    }
    Ok(Document {
        sequence,
        published_at: published,
        expires_at: expires,
        engines,
    })
}

/// `_read(path, product=product)`: the document at `path`, validated, or none where there is none or it is refused.
pub fn read(path: &Path, product: Option<Product>) -> Option<Document> {
    let size = std::fs::metadata(path).ok()?.len();
    if size > MAX_BYTES as u64 {
        return None;
    }
    let raw = car_machine::pyfile::read(path).ok()?;
    validate(&raw, product).ok()
}

/// `_fresh(document, now)`.
fn fresh(document: Option<&Document>, now: f64) -> bool {
    document.is_some_and(|document| {
        document.published_at <= now + 86_400.0 && now < document.expires_at
    })
}

/// `adopt(state_dir, bundled=bundled, now=now, product=product)`: a download the bootstrap left, adopted (an atomic
/// replace of ADOPTED) only when valid, unexpired and newer than both what is adopted and what is bundled; then removed,
/// whatever it was.
pub fn adopt(state_dir: &Path, bundled: Option<&Path>, now: f64, product: Option<Product>) {
    adopt_beta(state_dir, bundled, now, product, false);
}

/// `expired(document, now)`: published no later than a day ahead (as [`fresh`] asks) and `now` at or past its
/// `expires_at` - the documents O1 keeps the FAILs of. Pure.
fn expired(document: &Document, now: f64) -> bool {
    document.published_at <= now + 86_400.0 && now >= document.expires_at
}

/// [`adopt`], and (`keep_old`, v0.6.27 beta.2 NU7) a valid download with a higher sequence than both the adopted and the
/// bundled documents that has EXPIRED is adopted too, as an old document, while the adopted one is not fresh: a fresh
/// adopted document is never replaced by an expired one, a future-dated download is never adopted, and whatever is not
/// adopted is removed as before. With `keep_old` false it is v0.6.26's `adopt` exactly.
pub fn adopt_beta(
    state_dir: &Path,
    bundled: Option<&Path>,
    now: f64,
    product: Option<Product>,
    keep_old: bool,
) {
    let download = state_dir.join(DOWNLOAD);
    if !download.is_file() {
        return;
    }
    let found = read(&download, product);
    let floor = [
        Some(state_dir.join(ADOPTED)),
        bundled.map(Path::to_path_buf),
    ]
    .iter()
    .flatten()
    .filter_map(|path| read(path, product))
    .map(|document| document.sequence)
    .max()
    .unwrap_or(0);
    let newer = found
        .as_ref()
        .is_some_and(|document| document.sequence > floor);
    let old = keep_old
        && found
            .as_ref()
            .is_some_and(|document| expired(document, now))
        && !fresh(read(&state_dir.join(ADOPTED), product).as_ref(), now);
    if (fresh(found.as_ref(), now) || old)
        && newer
        && car_machine::pyfile::replace(&download, state_dir.join(ADOPTED)).is_ok()
    {
        return;
    }
    let _ = std::fs::remove_file(&download);
}

/// `in_force(state_dir, bundled=bundled, now=now, product=product)`: the document in force now - the adopted one or the
/// bundled one, whichever valid and unexpired one has the higher sequence - or none.
pub fn in_force(
    state_dir: Option<&Path>,
    bundled: Option<&Path>,
    now: f64,
    product: Option<Product>,
) -> Option<Document> {
    in_force_beta(state_dir, bundled, now, product, false)
}

/// [`in_force`] whose adoption keeps old documents where `keep_old` (v0.6.27 beta.2 NU7, [`adopt_beta`]).
pub fn in_force_beta(
    state_dir: Option<&Path>,
    bundled: Option<&Path>,
    now: f64,
    product: Option<Product>,
    keep_old: bool,
) -> Option<Document> {
    if let Some(folder) = state_dir {
        adopt_beta(folder, bundled, now, product, keep_old);
    }
    held_in_force(state_dir, bundled, now, product)
}

/// The document in force among those already there (the adopted and the bundled ones), adopting nothing: what
/// [`in_force`] answers after its adoption. Reads only.
fn held_in_force(
    state_dir: Option<&Path>,
    bundled: Option<&Path>,
    now: f64,
    product: Option<Product>,
) -> Option<Document> {
    let mut candidates: Vec<Option<Document>> = Vec::new();
    if let Some(bundled) = bundled {
        candidates.push(read(bundled, product));
    }
    if let Some(folder) = state_dir {
        candidates.push(read(&folder.join(ADOPTED), product));
    }
    let mut best: Option<Document> = None;
    for document in candidates.into_iter().flatten() {
        if !fresh(Some(&document), now) {
            continue;
        }
        // `max` keeps the first of equals.
        if best
            .as_ref()
            .is_none_or(|held| document.sequence > held.sequence)
        {
            best = Some(document);
        }
    }
    best
}

/// `overlay(table, document, engine)`: `table` with `document`'s verdicts for exactly `engine` laid over it by the trust
/// rules. Pure.
pub fn overlay(table: &Table, document: Option<&Document>, engine: Option<&str>) -> Table {
    let mut found = table.clone();
    let (Some(document), Some(engine)) = (document, engine) else {
        return found;
    };
    for (measurement, (verdict, _recorded)) in document.engine(engine).into_iter().flatten() {
        let built = found.get(measurement).cloned();
        let (built_verdict, built_on) = match &built {
            Some((verdict, on)) => (Some(*verdict), Some(on.as_str())),
            None => (None, None),
        };
        if built_verdict == Some(Verdict::Fail) {
            continue;
        }
        if *verdict == Verdict::Fail {
            found.insert(*measurement, (Verdict::Fail, engine.to_owned()));
        } else if built_verdict.is_none() || built_on != Some(engine) {
            found.insert(*measurement, (Verdict::Pass, engine.to_owned()));
        }
    }
    found
}

/// O1: the newest valid document among the adopted and the bundled ones that has EXPIRED (published no later than a
/// day ahead, `now` at or past its `expires_at`) and that no fresh document in force supersedes (a higher sequence), or
/// none.
pub fn lapsed(
    state_dir: Option<&Path>,
    bundled: Option<&Path>,
    now: f64,
    product: Option<Product>,
    in_force: Option<&Document>,
) -> Option<Document> {
    let mut candidates: Vec<Option<Document>> = Vec::new();
    if let Some(bundled) = bundled {
        candidates.push(read(bundled, product));
    }
    if let Some(folder) = state_dir {
        candidates.push(read(&folder.join(ADOPTED), product));
    }
    let mut best: Option<Document> = None;
    for document in candidates.into_iter().flatten() {
        if !expired(&document, now)
            || in_force.is_some_and(|held| held.sequence >= document.sequence)
        {
            continue;
        }
        if best
            .as_ref()
            .is_none_or(|held| document.sequence > held.sequence)
        {
            best = Some(document);
        }
    }
    best
}

/// O1: `table` with the FAIL verdicts `lapsed` holds for exactly `engine` kept (its passes count for nothing). Pure.
pub fn keep_fails(table: &Table, lapsed: Option<&Document>, engine: Option<&str>) -> Table {
    let mut found = table.clone();
    let (Some(document), Some(engine)) = (lapsed, engine) else {
        return found;
    };
    for (measurement, (verdict, _recorded)) in document.engine(engine).into_iter().flatten() {
        if *verdict == Verdict::Fail {
            found.insert(*measurement, (Verdict::Fail, engine.to_owned()));
        }
    }
    found
}

/// `table_for(paths, engine, table=table, now=now)`: this build's table with the data in force laid over it, for the
/// Codex `engine` in force on the installation whose state folder is `state_dir` - and (O1) the fails of an expired
/// document nothing newer supersedes.
pub fn table_for(
    state_dir: Option<&Path>,
    engine: Option<&str>,
    table: &Table,
    now: f64,
    product: Option<Product>,
) -> Table {
    table_for_beta(state_dir, engine, table, now, product, false)
}

/// [`table_for`] whose adoption keeps old documents where `keep_old` (v0.6.27 beta.2 NU7: the product's; [`adopt_beta`]).
pub fn table_for_beta(
    state_dir: Option<&Path>,
    engine: Option<&str>,
    table: &Table,
    now: f64,
    product: Option<Product>,
    keep_old: bool,
) -> Table {
    table_and_lapsed_beta(state_dir, engine, table, now, product, keep_old).0
}

/// `table_for`, and (O1's words, seat auditleft) the measurements whose FAIL for exactly `engine` stands only because an
/// expired document keeps it: the data in force and this build's table laid together do not say FAIL for them.
pub fn table_and_lapsed(
    state_dir: Option<&Path>,
    engine: Option<&str>,
    table: &Table,
    now: f64,
    product: Option<Product>,
) -> (Table, Vec<Measurement>) {
    table_and_lapsed_beta(state_dir, engine, table, now, product, false)
}

/// [`table_and_lapsed`] whose adoption keeps old documents where `keep_old`, as [`table_for_beta`]'s.
pub fn table_and_lapsed_beta(
    state_dir: Option<&Path>,
    engine: Option<&str>,
    table: &Table,
    now: f64,
    product: Option<Product>,
    keep_old: bool,
) -> (Table, Vec<Measurement>) {
    let found = in_force_beta(state_dir, None, now, product, keep_old);
    let laid = overlay(table, found.as_ref(), engine);
    let kept = keep_fails(
        &laid,
        lapsed(state_dir, None, now, product, found.as_ref()).as_ref(),
        engine,
    );
    let only_lapsed = kept
        .iter()
        .filter(|(measurement, (verdict, _))| {
            *verdict == Verdict::Fail
                && laid.get(*measurement).map(|(verdict, _)| *verdict) != Some(Verdict::Fail)
        })
        .map(|(measurement, _)| *measurement)
        .collect();
    (kept, only_lapsed)
}

/// v0.6.27 beta.2 (NU7): Diagnostics' `compat_data` - the old document whose FAILs O1 keeps for the engine in force
/// ([`lapsed`]: expired, and no fresh document with a sequence as high in force), labelled `old`, as [`summary`] gives it:
/// `{"label": "old", "sequence", "published_at", "expires_at", "engines"}`; `None` (no row) where none is kept, so the
/// export says nothing it did not before. Reads only: adopts nothing, writes nothing. Content-free: numbers.
pub fn old_label(state_dir: Option<&Path>, now: f64, product: Option<Product>) -> Option<Value> {
    let found = held_in_force(state_dir, None, now, product);
    let old = lapsed(state_dir, None, now, product, found.as_ref())?;
    let summary = summary(Some(&old)).into_object().ok()?;
    let mut shown = Map::new();
    shown.insert("label".into(), Value::from("old"));
    for (key, value) in summary {
        shown.insert(key, value);
    }
    Some(Value::Object(shown))
}

/// `summary(document)`: what the Dashboard may say of the data in force.
pub fn summary(document: Option<&Document>) -> Value {
    let mut out = Map::new();
    match document {
        None => {
            out.insert("sequence".into(), Value::Null);
        }
        Some(document) => {
            out.insert("sequence".into(), Value::from(document.sequence));
            out.insert("published_at".into(), Value::Float(document.published_at));
            out.insert("expires_at".into(), Value::Float(document.expires_at));
            out.insert("engines".into(), Value::from(document.engines.len() as i64));
        }
    }
    Value::Object(out)
}

/// Stand-ins for what `json.dumps` writes as `NaN`, `Infinity` and `-Infinity` (its default `allow_nan=True`), which
/// car-machine's writer refuses: written as these words, then put back as Python's literals.
const NOT_FINITE: [(&str, &str); 3] = [
    ("\u{e000}compatdata NaN\u{e000}", "NaN"),
    ("\u{e000}compatdata Infinity\u{e000}", "Infinity"),
    ("\u{e000}compatdata -Infinity\u{e000}", "-Infinity"),
];

fn finite(value: &Value) -> Value {
    match value {
        Value::Float(number) if !number.is_finite() => {
            let index = if number.is_nan() {
                0
            } else if *number > 0.0 {
                1
            } else {
                2
            };
            Value::from(NOT_FINITE[index].0)
        }
        Value::Array(items) => Value::Array(items.iter().map(finite).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, item)| (key.clone(), finite(item)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `dumps(document)`: a document as the admin program writes it - two-space JSON, ASCII, keys in order, one newline at
/// the end; `NaN` and the infinities as Python writes them. `None` where `json.dumps` raises (a nesting past its reach).
pub fn dumps(document: &Value) -> Option<String> {
    let options = Options::new().indent(2).ensure_ascii(true);
    let mut text = to_string(&finite(document), &options).ok()?;
    for (stand_in, literal) in NOT_FINITE {
        let written = to_string(&Value::from(stand_in), &options).ok()?;
        text = text.replace(&written, literal);
    }
    Some(text + "\n")
}

/// Where the paths of an installation keep the data: its state folder (`paths.state_dir`).
pub fn state_dir(paths: &car_config::Paths) -> PathBuf {
    PathBuf::from(&paths.state_dir)
}

#[cfg(test)]
#[path = "compatdata_nu7_tests.rs"]
mod nu7_tests;

#[cfg(test)]
mod o1_tests {
    //! O1: an expired document keeps its FAILs for the exact engine until a fresh, newer one is in force.
    use super::*;

    const ENGINE: &str = "codex-cli 0.165.0-alpha.9";
    const DAY: f64 = 86_400.0;
    const NOW: f64 = 1_790_000_000.0;

    fn iso(seconds: f64) -> String {
        let days = (seconds / DAY).floor() as i64;
        let rest = seconds as i64 - days * 86_400;
        // Civil from days (Howard Hinnant's algorithm).
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = yoe + era * 400 + i64::from(m <= 2);
        format!(
            "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
            rest / 3600,
            rest % 3600 / 60,
            rest % 60
        )
    }

    fn document(sequence: i64, published: f64, expires: f64, verdicts: &[(&str, &str)]) -> String {
        let measurements: Vec<String> = verdicts
            .iter()
            .map(|(name, verdict)| {
                format!(
                    "\"{name}\": {{\"verdict\": \"{verdict}\", \"recorded_at\": \"{}\", \"evidence\": \"{}\"}}",
                    format_args!("{}Z", &iso(published - 7200.0)[..16]),
                    evidence_path(ENGINE, name)
                )
            })
            .collect();
        format!(
            "{{\"format\": \"{FORMAT}\", \"sequence\": {sequence}, \"published_at\": \"{}\", \"expires_at\": \"{}\", \
             \"min_product\": \"0.6.20\", \"engines\": [{{\"version\": \"{ENGINE}\", \"measurements\": {{{}}}}}]}}",
            iso(published),
            iso(expires),
            measurements.join(", ")
        )
    }

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("car-adv-o1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn verdict(table: &Table, name: &str) -> Option<Verdict> {
        let measurement = crate::vocabulary::parse::<Measurement>(name).unwrap();
        table.get(&measurement).map(|(verdict, _)| *verdict)
    }

    #[test]
    fn an_expired_documents_fails_stand_and_its_passes_lapse() {
        let state = folder("expired");
        let raw = document(
            5,
            NOW - 100.0 * DAY,
            NOW - DAY,
            &[("mimg", "fail"), ("mopen", "pass")],
        );
        assert!(validate(raw.as_bytes(), Some((0, 6, 27))).is_ok(), "{raw}");
        std::fs::write(state.join(ADOPTED), &raw).unwrap();
        let table = Table::new();
        let found = table_for(Some(&state), Some(ENGINE), &table, NOW, Some((0, 6, 27)));
        assert_eq!(verdict(&found, "mimg"), Some(Verdict::Fail));
        assert_eq!(verdict(&found, "mopen"), None);
        // Another engine: rule 2, nothing.
        let other = table_for(
            Some(&state),
            Some("codex-cli 0.1.0"),
            &table,
            NOW,
            Some((0, 6, 27)),
        );
        assert_eq!(verdict(&other, "mimg"), None);
        // Before it expired it was in force whole.
        let before = table_for(
            Some(&state),
            Some(ENGINE),
            &table,
            NOW - 2.0 * DAY,
            Some((0, 6, 27)),
        );
        assert_eq!(verdict(&before, "mopen"), Some(Verdict::Pass));
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn a_fresh_newer_document_supersedes_it() {
        let expired = document(5, NOW - 100.0 * DAY, NOW - DAY, &[("mimg", "fail")]);
        let newer = document(6, NOW - 3600.0, NOW + 80.0 * DAY, &[("mimg", "pass")]);
        let older = document(4, NOW - 3600.0, NOW + 80.0 * DAY, &[("mimg", "pass")]);
        for (fresh, wanted) in [(&newer, Some(Verdict::Pass)), (&older, Some(Verdict::Fail))] {
            let state = folder("supersede");
            let bundled = state.join("bundled.json");
            std::fs::write(state.join(ADOPTED), &expired).unwrap();
            std::fs::write(&bundled, fresh).unwrap();
            let held = in_force(Some(&state), Some(&bundled), NOW, Some((0, 6, 27)));
            let laid = overlay(&Table::new(), held.as_ref(), Some(ENGINE));
            let gone = lapsed(
                Some(&state),
                Some(&bundled),
                NOW,
                Some((0, 6, 27)),
                held.as_ref(),
            );
            let kept = keep_fails(&laid, gone.as_ref(), Some(ENGINE));
            assert_eq!(verdict(&kept, "mimg"), wanted);
            let _ = std::fs::remove_dir_all(&state);
        }
    }

    #[test]
    fn the_fails_only_an_expired_document_keeps_are_named() {
        let state = folder("named");
        let raw = document(
            5,
            NOW - 100.0 * DAY,
            NOW - DAY,
            &[("mimg", "fail"), ("mopen", "pass")],
        );
        std::fs::write(state.join(ADOPTED), &raw).unwrap();
        let mimg = crate::vocabulary::parse::<Measurement>("mimg").unwrap();
        let (table, named) = table_and_lapsed(
            Some(&state),
            Some(ENGINE),
            &Table::new(),
            NOW,
            Some((0, 6, 27)),
        );
        assert_eq!(verdict(&table, "mimg"), Some(Verdict::Fail));
        assert_eq!(named, vec![mimg]);
        // A fail this build's own table says is not the expired data's.
        let mut built = Table::new();
        built.insert(mimg, (Verdict::Fail, ENGINE.to_owned()));
        let (_, named) =
            table_and_lapsed(Some(&state), Some(ENGINE), &built, NOW, Some((0, 6, 27)));
        assert!(named.is_empty());
        // While it is in force its fail is the data in force's, not an expired one's.
        let (_, named) = table_and_lapsed(
            Some(&state),
            Some(ENGINE),
            &Table::new(),
            NOW - 2.0 * DAY,
            Some((0, 6, 27)),
        );
        assert!(named.is_empty());
        let _ = std::fs::remove_dir_all(&state);
    }

    #[test]
    fn a_future_dated_or_damaged_document_keeps_nothing() {
        let state = folder("future");
        let future = document(5, NOW + 2.0 * DAY, NOW + 90.0 * DAY, &[("mimg", "fail")]);
        std::fs::write(state.join(ADOPTED), &future).unwrap();
        let found = table_for(
            Some(&state),
            Some(ENGINE),
            &Table::new(),
            NOW,
            Some((0, 6, 27)),
        );
        assert_eq!(verdict(&found, "mimg"), None);
        std::fs::write(state.join(ADOPTED), b"{").unwrap();
        let found = table_for(
            Some(&state),
            Some(ENGINE),
            &Table::new(),
            NOW,
            Some((0, 6, 27)),
        );
        assert_eq!(verdict(&found, "mimg"), None);
        let _ = std::fs::remove_dir_all(&state);
    }
}
