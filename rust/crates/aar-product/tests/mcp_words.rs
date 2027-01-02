//! Hold the Rust shared core's MCP server against 0.1.4 Python (`golden/mcp_014.json`),
//! field by field, over the same made-up home and fixed clock.
//!
//! Every difference must appear in `golden/MCP-DIFFERENCES.md`, and every row in that
//! table must still differ. Never changes anything under `rust/base`.
#[path = "mcp_support/host.rs"]
mod host;

use aar_product::Antigravity;
use car_control::{
    Control,
    host::SystemHost,
    mcp::server::{Apart, Server},
};
use car_machine::{
    json::{self, Map, Value},
    pyval,
};
use car_policy::plug::Guarded;
use car_watcher::{checkhost::WatcherHost, parts::AppParts};
use host::{FixedHost, Scenario, StubLaunched};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

const GOLDEN_JSON: &str = include_str!("../golden/mcp_014.json");
const DIFF_TABLE: &str = include_str!("../golden/MCP-DIFFERENCES.md");
const VALID_VERDICTS: [&str; 3] = ["must be ours before a release", "harmless", "Rust is right"];
const VALID_GROUPS: [&str; 3] = ["a names row", "a catalog key", "code"];

struct Scratch(PathBuf);
impl Scratch {
    fn new(label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap();
        let name = format!(
            "mcp-words-{label}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = root.join("target/scratch").join(name);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn as_obj(value: &Value) -> &Map {
    match value {
        Value::Object(map) => map,
        other => panic!("expected object: {other:?}"),
    }
}

fn check_page(html: &str) {
    let lower = html.to_ascii_lowercase();
    for word in [
        "__codex_auto_resume",
        "codex auto resume",
        "openai",
        "chatgpt",
    ] {
        assert!(!lower.contains(word), "{word}");
    }
    // These are wire identifiers, including the cause used in panel.js, never labels.
    let mut visible = lower;
    for identifier in [
        "start_with_codex",
        "msg.toast_button_open_codex",
        "codex_changed",
        "power.wait.codex_unknown",
    ] {
        visible = visible.replace(identifier, "");
    }
    assert!(
        !visible.contains("codex"),
        "foreign word outside the wire names"
    );
    assert!(html.contains(include_str!("../assets/panel/panel.js")));
    for global in ["STRINGS", "CATALOGS", "LOCALE"] {
        assert!(html.contains(&format!("window.__ANTIGRAVITY_AUTO_RESUME_{global}__=")));
    }
    for key in car_words::l10n::LEFT_OUT {
        assert!(!html.contains(&format!("\"{key}\":")), "{key}");
    }
}

fn summarize_response(method: &str, response: Value) -> Value {
    if method != "resources/read" {
        return response;
    }
    let mut top = response.into_object().unwrap();
    if let Some(res_val) = top.shift_remove("result") {
        let mut result = res_val.into_object().unwrap();
        if let Some(contents_val) = result.shift_remove("contents") {
            let summarized = contents_val
                .into_array()
                .unwrap()
                .into_iter()
                .map(|entry| {
                    let mut obj = entry.into_object().unwrap();
                    if let Some(text_val) = obj.shift_remove("text") {
                        let html = pyval::text(&text_val).unwrap();
                        check_page(html);
                        let len = html.chars().count() as i64;
                        obj.insert("text_len".into(), Value::from(len));
                    }
                    Value::Object(obj)
                })
                .collect();
            result.insert("contents".into(), Value::Array(summarized));
        }
        top.insert("result".into(), Value::Object(result));
    }
    Value::Object(top)
}

fn compact(v: &Value) -> String {
    json::to_string(v, &json::Options::wire()).unwrap()
}

fn num_equal(a: &Value, b: &Value) -> bool {
    let f = |v: &Value| match v {
        Value::Int(i) => i.as_i64().map(|n| n as f64),
        Value::Float(x) => Some(*x),
        _ => None,
    };
    matches!((f(a), f(b)), (Some(x), Some(y)) if x == y)
}

fn array_key(path: &str, item: &Value) -> Option<String> {
    let field = match path.rsplit('.').next() {
        Some("tools" | "schema") => "name",
        Some("resources") => "uri",
        Some("pending") => "interruption_id",
        _ => return None,
    };
    match item {
        Value::Object(m) => m.get(field).and_then(pyval::text).map(str::to_owned),
        _ => None,
    }
}

fn diff_opt(
    path: String,
    py: Option<&Value>,
    rs: Option<&Value>,
    out: &mut BTreeMap<String, (String, String)>,
) {
    match (py, rs) {
        (Some(p), Some(r)) => diff_values(&path, p, r, out),
        (Some(p), None) => drop(out.insert(path, (compact(p), "<absent>".into()))),
        (None, Some(r)) => drop(out.insert(path, ("<absent>".into(), compact(r)))),
        (None, None) => {}
    }
}

fn diff_values(path: &str, py: &Value, rs: &Value, out: &mut BTreeMap<String, (String, String)>) {
    // Whether this PC has `agy` is no difference between the two programs.
    let here = path.ends_with(".agy_found") && matches!((py, rs), (Value::Bool(_), Value::Bool(_)));
    if here || py == rs || num_equal(py, rs) {
        return;
    }
    match (py, rs) {
        (Value::Object(pm), Value::Object(rm)) => {
            let keys: BTreeSet<&str> = pm
                .keys()
                .chain(rm.keys())
                .filter_map(|k| k.as_str())
                .collect();
            for key in keys {
                diff_opt(format!("{path}.{key}"), pm.get(key), rm.get(key), out);
            }
        }
        (Value::Array(pa), Value::Array(ra)) => {
            let keyed = (!pa.is_empty() || !ra.is_empty())
                && pa
                    .iter()
                    .chain(ra.iter())
                    .all(|v| array_key(path, v).is_some());
            if keyed {
                let pm: BTreeMap<_, _> = pa
                    .iter()
                    .map(|v| (array_key(path, v).unwrap(), v))
                    .collect();
                let rm: BTreeMap<_, _> = ra
                    .iter()
                    .map(|v| (array_key(path, v).unwrap(), v))
                    .collect();
                let names: BTreeSet<_> = pm.keys().chain(rm.keys()).collect();
                for name in names {
                    diff_opt(
                        format!("{path}[{name}]"),
                        pm.get(name).copied(),
                        rm.get(name).copied(),
                        out,
                    );
                }
                let py_ord: Vec<_> = pa.iter().filter_map(|v| array_key(path, v)).collect();
                let rs_ord: Vec<_> = ra.iter().filter_map(|v| array_key(path, v)).collect();
                if py_ord.len() == rs_ord.len() && py_ord != rs_ord && pm.keys().eq(rm.keys()) {
                    out.insert(
                        format!("{path}.$order"),
                        (format!("{py_ord:?}"), format!("{rs_ord:?}")),
                    );
                }
            } else if pa.len() == ra.len() {
                for (i, (pv, rv)) in pa.iter().zip(ra.iter()).enumerate() {
                    diff_values(&format!("{path}[{i}]"), pv, rv, out);
                }
            } else {
                out.insert(path.to_owned(), (compact(py), compact(rs)));
            }
        }
        _ => drop(out.insert(path.to_owned(), (compact(py), compact(rs)))),
    }
}

fn collect_diffs() -> BTreeMap<String, (String, String)> {
    let golden = json::from_str(GOLDEN_JSON).unwrap().into_object().unwrap();
    let meta = as_obj(golden.get("meta").unwrap());
    let now = match meta.get("now").unwrap() {
        Value::Float(x) => *x,
        Value::Int(i) => i.as_i64().unwrap() as f64,
        other => panic!("unexpected now: {other:?}"),
    };
    let version = pyval::text(meta.get("version").unwrap())
        .unwrap()
        .to_owned();
    let scratch = Scratch::new("run");
    let (home, desktop) = (scratch.0.join("home"), scratch.0.join("desktop"));
    let state_dir = home.join("config");
    fs::create_dir_all(&state_dir).unwrap();
    fs::create_dir_all(&desktop).unwrap();

    let db = rusqlite::Connection::open(state_dir.join("state.sqlite")).unwrap();
    let Value::Array(seed_sql) = golden.get("seed_sql").unwrap() else {
        panic!("seed_sql")
    };
    let script: String = seed_sql
        .iter()
        .map(|l| format!("{}\n", pyval::text(l).unwrap()))
        .collect();
    db.execute_batch(&script).unwrap();
    drop(db);

    let home_str = home.to_str().unwrap();
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(3)
        .unwrap();
    let repo_str = repo_root.to_str().unwrap();
    let product = Arc::new(Antigravity::keeping_data_in(&desktop));
    let sys_host = SystemHost::for_app(repo_str, product.clone());
    let plug = Arc::new(Guarded::null());
    let watcher_host = WatcherHost::system(Arc::new(sys_host), plug.clone(), repo_str)
        .with_parts(product as Arc<dyn AppParts>);
    let scenario = Arc::new(Mutex::new(Scenario::default()));
    let fixed = Arc::new(FixedHost {
        inner: Arc::new(watcher_host),
        now,
        version,
        scenario: scenario.clone(),
        monotonic: Mutex::new(100.0),
    });
    let control = Control::new(
        car_watcher::app::paths(Some(home_str), repo_str).unwrap(),
        fixed,
        plug,
    );

    let apart_scenario = scenario.clone();
    let start_apart = move |_: &Control| {
        let mut s = apart_scenario.lock().unwrap();
        s.launched = true;
        Ok(Apart {
            process: Box::new(StubLaunched(s.exits)),
            ends_with_job: s.ends_with_job,
        })
    };
    let mut server = Server::new(&control).with_start_apart(&start_apart);

    let Value::Array(calls) = golden.get("calls").unwrap() else {
        panic!("calls")
    };
    let mut diffs = BTreeMap::new();
    for entry in calls {
        let obj = as_obj(entry);
        let case = pyval::text(obj.get("case").unwrap()).unwrap();
        scenario
            .lock()
            .unwrap()
            .apply(obj.get("scenario").and_then(pyval::text));
        let request = as_obj(obj.get("request").unwrap());
        let method = pyval::text(request.get("method").unwrap()).unwrap();
        let raw = server.handle(request).expect("expected JSON-RPC response");
        diff_values(
            case,
            obj.get("response").unwrap(),
            &summarize_response(method, raw),
            &mut diffs,
        );
    }
    diffs
}

fn parse_table(markdown: &str) -> BTreeMap<String, (String, String, String)> {
    let mut entries = BTreeMap::new();
    let mut group: Option<String> = None;
    for line in markdown.lines().map(str::trim) {
        if let Some(heading) = line.strip_prefix("## ") {
            group = Some(heading.trim().to_owned());
            continue;
        }
        if !line.starts_with('|') || !line.ends_with('|') {
            continue;
        }
        let cols: Vec<&str> = line[1..line.len() - 1].split('|').map(str::trim).collect();
        if cols.len() != 5 || cols[0] == "Path" || cols[0].chars().all(|c| c == '-' || c == ':') {
            continue;
        }
        let g = group
            .as_deref()
            .expect("table row must appear under a group heading");
        assert!(VALID_GROUPS.contains(&g), "unknown group: {g:?}");
        let (path, loc, verdict) = (
            cols[0].trim_matches('`').to_owned(),
            cols[1].trim_matches('`').to_owned(),
            cols[4].to_owned(),
        );
        assert!(!loc.is_empty(), "missing core file:line for {path}");
        assert!(
            VALID_VERDICTS.contains(&verdict.as_str()),
            "invalid verdict {verdict:?} for {path}"
        );
        assert!(
            entries
                .insert(path.clone(), (loc, g.to_owned(), verdict))
                .is_none(),
            "duplicate row: {path}"
        );
    }
    entries
}

fn check_table(
    observed: &BTreeMap<String, (String, String)>,
    markdown: &str,
) -> Result<(), String> {
    let documented = parse_table(markdown);
    let missing: Vec<_> = observed
        .iter()
        .filter(|(p, _)| !documented.contains_key(*p))
        .collect();
    let stale: Vec<_> = documented
        .keys()
        .filter(|p| !observed.contains_key(*p))
        .collect();
    if missing.is_empty() && stale.is_empty() {
        return Ok(());
    }
    let mut msg = String::new();
    if !missing.is_empty() {
        msg.push_str(&format!("\nUnlisted differences ({}):\n", missing.len()));
        for (path, (py, rs)) in &missing {
            msg.push_str(&format!("  {path}\n    PY: {py}\n    RS: {rs}\n"));
        }
    }
    if !stale.is_empty() {
        msg.push_str(&format!("\nStale entries ({}):\n", stale.len()));
        for path in &stale {
            msg.push_str(&format!("  {path}\n"));
        }
    }
    Err(msg)
}

#[test]
fn mcp_differences_table_matches_live_comparison() {
    let observed = collect_diffs();
    if let Err(msg) = check_table(&observed, DIFF_TABLE) {
        panic!("{msg}");
    }
}

#[test]
fn table_check_rejects_unlisted_and_stale_entries() {
    let mut observed = BTreeMap::new();
    observed.insert("a.b".into(), ("1".into(), "2".into()));
    let good = "## code\n| Path | Core | PY | RS | Verdict |\n|---|---|---|---|---|\n| `a.b` | `x.rs:1` | 1 | 2 | harmless |\n";
    assert!(check_table(&observed, good).is_ok());
    let missing = "## code\n| Path | Core | PY | RS | Verdict |\n|---|---|---|---|---|\n";
    assert!(
        check_table(&observed, missing)
            .unwrap_err()
            .contains("Unlisted differences")
    );
    let stale = format!("{good}| `c.d` | `x.rs:2` | 3 | 4 | harmless |\n");
    assert!(
        check_table(&observed, &stale)
            .unwrap_err()
            .contains("Stale entries")
    );
}
