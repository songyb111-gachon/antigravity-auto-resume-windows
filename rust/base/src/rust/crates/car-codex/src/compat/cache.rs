//! `compat/cache.py`: the fetched copy of the data - read, judged against the bundled baseline, imported - and the
//! local checks' helpers.

use std::path::Path;

use car_machine::compat::model::{
    Document, EPOCH_MAX, EPOCH_MIN, MAX_CACHE_BYTES, MAX_DOCUMENT_BYTES, decode, validate_document,
};
use car_machine::domain::states::epoch;
use car_machine::json::{Map, Options, Str, Value, to_string};
use car_machine::pyval;
use car_machine::vocab_gen::compat_model as words;

use super::files::{load_bundled, read_capped, write_json_atomic};
use super::standing::{RESULTS, Source, UNAVAILABLE, accepted_word, document_standing};

/// The cache as a reader may use it (the reference's dict).
#[derive(Clone, Debug, PartialEq)]
pub struct Cache {
    /// Set only when its data may apply (a restricting standing).
    pub document: Option<Document>,
    pub unreadable: bool,
    pub state: &'static str,
    pub sequence: Option<i64>,
    pub fetched_at: Option<f64>,
    pub origin: Option<String>,
    pub raw: Value,
    /// The document as validated, for `judge_cache`.
    pub validated: Option<Document>,
}

impl Cache {
    /// The dict the reference returns, documents as `Document::to_value` writes them.
    pub fn to_value(&self) -> Value {
        let mut out = Map::new();
        let document =
            |found: &Option<Document>| found.as_ref().map_or(Value::Null, Document::to_value);
        out.insert(Str::from("document"), document(&self.document));
        out.insert(Str::from("state"), Value::from(self.state));
        out.insert(
            Str::from("sequence"),
            self.sequence.map_or(Value::Null, Value::from),
        );
        out.insert(
            Str::from("fetched_at"),
            self.fetched_at.map_or(Value::Null, Value::Float),
        );
        out.insert(
            Str::from("origin"),
            self.origin.as_deref().map_or(Value::Null, Value::from),
        );
        out.insert(Str::from("raw"), self.raw.clone());
        out.insert(Str::from("validated"), document(&self.validated));
        Value::Object(out)
    }
}

/// `_cache_empty(state)`.
pub fn cache_empty(state: &'static str) -> Cache {
    Cache {
        document: None,
        unreadable: false,
        state,
        sequence: None,
        fetched_at: None,
        origin: None,
        raw: Value::Null,
        validated: None,
    }
}

fn get<'a>(value: &'a Value, key: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    match value {
        Value::Object(map) => map.get(key).unwrap_or(&NULL),
        _ => &NULL,
    }
}

/// `read_cache(path, bundled=, product=, now=)`: validated whole, then judged against the baseline and the clock.
pub fn read_cache(path: &str, bundled: Option<&Document>, product: &str, now: f64) -> Cache {
    let unavailable = || Cache {
        unreadable: true,
        ..cache_empty("rejected")
    };
    match Path::new(path).try_exists() {
        Ok(false) => return cache_empty("absent"),
        Err(_) => return unavailable(),
        Ok(true) => {}
    }
    let read = (|| {
        let envelope = decode(&read_capped(path, MAX_CACHE_BYTES)?, MAX_CACHE_BYTES)?;
        if !matches!(envelope, Value::Object(_))
            || !pyval::is(get(&envelope, "format"), words::CACHE_FORMAT)
            || !pyval::in_tuple(get(&envelope, "origin"), words::CACHE_ORIGINS)
        {
            return Ok(None);
        }
        let fetched = get(&envelope, "fetched_at");
        if !epoch(fetched, EPOCH_MIN, EPOCH_MAX, false, false).unwrap_or(false) {
            return Ok(None);
        }
        let document = validate_document(get(&envelope, "document"))?;
        Ok::<_, car_machine::compat::model::DocumentError>(Some((envelope.clone(), document)))
    })();
    if matches!(&read,Err(e) if e.code=="unreadable") {
        return unavailable();
    }
    let Ok(Some((envelope, document))) = read else {
        return cache_empty("rejected");
    };
    let fetched = pyval::Num::of(get(&envelope, "fetched_at")).map(pyval::Num::as_f64);
    let cache = Cache {
        document: None,
        unreadable: false,
        state: "absent",
        sequence: Some(document.sequence),
        fetched_at: fetched,
        origin: pyval::text(get(&envelope, "origin")).map(str::to_owned),
        raw: get(&envelope, "document").clone(),
        validated: Some(document),
    };
    judge_cache(&cache, bundled, product, now)
}

/// `judge_cache(cache, bundled=, product=, now=)`: a cache `read_cache` returned, judged again at `now`.
pub fn judge_cache(cache: &Cache, bundled: Option<&Document>, product: &str, now: f64) -> Cache {
    let Some(validated) = &cache.validated else {
        return cache.clone();
    };
    // The one-day clock allowance admits an import, never a grant of trust.
    let standing = match document_standing(validated, product, bundled, now, false) {
        "ok" if validated.published_at > now => "from_the_future",
        state => state,
    };
    Cache {
        state: standing,
        document: words::RESTRICTING_STATES
            .contains(&standing)
            .then(|| validated.clone()),
        ..cache.clone()
    }
}

/// `_sources_of(bundled, cache)`: the documents in force, as `evidence_for` weighs them.
pub fn sources_of<'a>(bundled: Option<&'a Document>, cache: &'a Cache) -> Vec<Source<'a>> {
    vec![
        ("bundled", bundled, true),
        (
            "cache",
            cache.document.as_ref(),
            words::TRUSTING_STATES.contains(&cache.state),
        ),
    ]
}

/// `data_in_force(paths, product=, now=)`: the bundled baseline and the cache, read and judged now.
pub fn data_in_force(
    bundled_path: &str,
    cache_path: &str,
    product: &str,
    now: f64,
) -> (Option<Document>, Cache) {
    let (bundled, _) = load_bundled(bundled_path, product);
    let cache = read_cache(cache_path, bundled.as_ref(), product, now);
    (bundled, cache)
}

/// `engine_word(paths, version, now=)`: what the registry data in force says about an engine that passed its checks.
pub fn engine_word(
    bundled_path: &str,
    cache_path: &str,
    version: &Value,
    product: &str,
    now: f64,
) -> &'static str {
    let (bundled, cache) = data_in_force(bundled_path, cache_path, product, now);
    if cache.unreadable {
        return "unknown";
    }
    accepted_word(version, &sources_of(bundled.as_ref(), &cache))
}

fn refused(reason: &str, sequence: Option<i64>) -> Value {
    let mut out = Map::new();
    out.insert(Str::from("imported"), Value::Bool(false));
    out.insert(Str::from("reason"), Value::from(reason));
    out.insert(
        Str::from("sequence"),
        sequence.map_or(Value::Null, Value::from),
    );
    out.insert(Str::from("cache"), Value::Null);
    Value::Object(out)
}

/// `Path(file).suffix` as pathlib gives it (3.13): from the last dot of the name, where that dot is neither its first
/// nor its last character.
fn suffix(file: &str) -> String {
    let name = crate::paths::name_of(file);
    let chars: Vec<char> = name.chars().collect();
    match chars.iter().rposition(|c| *c == '.') {
        Some(at) if at > 0 && at < chars.len() - 1 => chars[at..].iter().collect(),
        _ => String::new(),
    }
}

/// `import_document(paths, file, origin=, product=, now=)`: validate one document and, only if it passes, make it
/// the cache. `ensure` is `paths.ensure()`.
#[allow(clippy::too_many_arguments)]
pub fn import_document(
    bundled_path: &str,
    cache_path: &str,
    ensure: &dyn Fn() -> bool,
    file: Option<&str>,
    origin: &Value,
    product: &str,
    now: f64,
) -> Value {
    if !pyval::in_tuple(origin, words::CACHE_ORIGINS) {
        return refused("invalid_field", None);
    }
    let json = crate::refold::points(".json");
    let Some(file) = file
        .filter(|file| crate::refold::lower_points(&crate::refold::points(&suffix(file))) == json)
    else {
        return refused("not_a_json_file", None);
    };
    let (raw, document) = match read_capped(file, MAX_DOCUMENT_BYTES)
        .and_then(|bytes| decode(&bytes, MAX_DOCUMENT_BYTES))
        .and_then(|raw| validate_document(&raw).map(|document| (raw, document)))
    {
        Ok(found) => found,
        Err(refusal) => return refused(refusal.code, None),
    };
    let (bundled, _) = load_bundled(bundled_path, product);
    let standing = document_standing(&document, product, bundled.as_ref(), now, false);
    let sequence = Some(document.sequence);
    match standing {
        "from_newer_product" => return refused("from_newer_product", sequence),
        "superseded" => return refused("rollback", sequence),
        "from_the_future" => return refused("from_the_future", sequence),
        "rejected" => return refused("invalid_field", sequence),
        _ => {}
    }
    let refusal = || {
        let current = read_cache(cache_path, bundled.as_ref(), product, now);
        if current.unreadable {
            return Some("unreadable");
        }
        (current.state != "rejected"
            && current
                .sequence
                .is_some_and(|held| document.sequence < held))
        .then_some("rollback")
    };
    if let Some(reason) = refusal() {
        return refused(reason, sequence);
    }
    let mut envelope = Map::new();
    envelope.insert(Str::from("format"), Value::from(words::CACHE_FORMAT));
    envelope.insert(Str::from("fetched_at"), Value::Float(now));
    envelope.insert(Str::from("origin"), origin.clone());
    envelope.insert(Str::from("document"), raw);
    let envelope = Value::Object(envelope);
    let encoded = to_string(
        &envelope,
        &Options::wire().separators(",", ":").sort_keys(true),
    )
    .unwrap_or_default();
    if encoded.len() > MAX_CACHE_BYTES {
        return refused("too_large", sequence);
    }
    if !ensure() {
        return refused("write_failed", sequence);
    }
    // Hold the config folder's existing settings lock across the last comparison and replace.
    // Preparation can take long enough for a second importer to have put a newer document there.
    let settings = Path::new(cache_path).with_file_name("settings.json");
    let Ok(_held) = car_policy::settings::hold(&settings) else {
        return refused("write_failed", sequence);
    };
    if let Some(reason) = refusal() {
        return refused(reason, sequence);
    }
    if write_json_atomic(cache_path, &envelope, car_config::names::CACHE_PREFIX).is_err() {
        return refused("write_failed", sequence);
    }
    let mut out = Map::new();
    out.insert(Str::from("imported"), Value::Bool(true));
    out.insert(Str::from("reason"), Value::Null);
    out.insert(Str::from("sequence"), Value::from(document.sequence));
    let state = if standing == "ok" && document.published_at > now {
        "from_the_future"
    } else {
        standing
    };
    out.insert(Str::from("cache"), Value::from(state));
    Value::Object(out)
}

/// `_coerce(result)`: a local check's result, or UNAVAILABLE.
pub fn coerce(result: &Value) -> &'static str {
    RESULTS
        .iter()
        .copied()
        .find(|word| pyval::is(result, word))
        .unwrap_or(UNAVAILABLE)
}

#[cfg(test)]
mod standards {
    use super::*;
    use std::fs;

    const PUBLISHED: f64 = 1_735_689_600.;
    const PRODUCT: &str = "0.6.26";

    fn scratch(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("car-registry-{}-{label}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        for seq in [1, 2, 3] {
            let doc = r#"{"format":"codex-auto-resume-compat/1","sequence":SEQ,"min_product":"0.6.5",
                "published_at":"2025-01-01T00:00:00Z","expires_at":"2025-01-03T00:00:00Z"}"#;
            fs::write(
                dir.join(format!("{seq}.json")),
                doc.replace("SEQ", &seq.to_string()),
            )
            .unwrap();
        }
        dir
    }

    fn import(dir: &Path, seq: i64, ensure: &dyn Fn() -> bool) -> Value {
        import_document(
            dir.join("1.json").to_str().unwrap(),
            dir.join("cache.json").to_str().unwrap(),
            ensure,
            dir.join(format!("{seq}.json")).to_str(),
            &Value::from("file"),
            PRODUCT,
            PUBLISHED - 3600.,
        )
    }

    #[test]
    fn a_locked_cache_neither_grants_access_nor_allows_an_import() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("locked");
        let file = dir.join("cache.json");
        assert_eq!(
            get(&import(&dir, 3, &|| true), "imported"),
            &Value::Bool(true)
        );
        let lock = fs::File::options()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        let word = engine_word(
            dir.join("1.json").to_str().unwrap(),
            file.to_str().unwrap(),
            &Value::from("0.1.0"),
            PRODUCT,
            PUBLISHED,
        );
        let called = std::cell::Cell::new(false);
        let answer = import(&dir, 2, &|| {
            called.set(true);
            true
        });
        drop(lock);
        let seq = read_cache(file.to_str().unwrap(), None, PRODUCT, PUBLISHED).sequence;
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(word, "unknown");
        assert!(!called.get());
        assert_eq!(get(&answer, "reason"), &Value::from("unreadable"));
        assert_eq!(seq, Some(3));
    }

    #[test]
    fn importing_tomorrows_document_does_not_grant_trust_today() {
        let dir = scratch("future");
        let answer = import(&dir, 2, &|| true);
        let cache = read_cache(
            dir.join("cache.json").to_str().unwrap(),
            None,
            PRODUCT,
            PUBLISHED - 3600.,
        );
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(get(&answer, "imported"), &Value::Bool(true), "{answer:?}");
        assert_eq!(get(&answer, "cache"), &Value::from(cache.state));
        assert_eq!(cache.state, "from_the_future");
        assert!(cache.document.is_some());
        assert!(!sources_of(None, &cache)[1].2);
        assert_eq!(judge_cache(&cache, None, PRODUCT, PUBLISHED).state, "ok");
    }

    #[test]
    fn a_newer_import_during_preparation_cannot_be_rolled_back() {
        let dir = scratch("race");
        let older = import(&dir, 2, &|| {
            let newer = import(&dir, 3, &|| true);
            assert_eq!(get(&newer, "imported"), &Value::Bool(true), "{newer:?}");
            true
        });
        let cache = read_cache(
            dir.join("cache.json").to_str().unwrap(),
            None,
            PRODUCT,
            PUBLISHED,
        );
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(cache.sequence, Some(3));
        assert_eq!(get(&older, "reason"), &Value::from("rollback"));
    }
}
