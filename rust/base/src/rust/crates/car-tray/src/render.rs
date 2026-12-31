//! Environment-only picture jobs. No tray, message loop or DLL is needed.
//! car-ui owns the file/stream protocol. Plans need the raw measure rows
//! too: equal styles still have distinct roles, bearings and metrics.
mod cases;
mod geometry;
mod host_case;
mod model;
mod placement;
mod session;
#[cfg(test)]
mod tests;
use crate::{plan::*, wire::*};
use car_machine::{caught::catch, json::Value};
use car_ui::render_job::{
    self, Json,
    host::{self, Pictures, Surfaces},
};
use std::{
    cell::Cell,
    io,
    path::{Path, PathBuf},
};
type Answer<T> = Result<T, String>;

fn json(v: &Value) -> Answer<Json> {
    encode(v)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "invalid surface value".into())
}
fn value(j: &Json) -> Value {
    decode(&j.to_string())
}
fn string(v: &Value) -> &str {
    if let Value::Str(s) = v {
        s.as_str().unwrap_or_default()
    } else {
        ""
    }
}
fn n(v: &Value) -> i32 {
    number(v).unwrap_or_default() as i32
}
fn at(v: &Value, i: usize) -> &Value {
    list(v).get(i).unwrap_or(&car_machine::json::NULL)
}
fn point(v: &Value) -> Option<(i32, i32)> {
    let [a, b] = list(v) else { return None };
    Some((n(a), n(b)))
}
fn bounds(v: &Value) -> Option<BoxPx> {
    let [a, b, c, d] = list(v) else { return None };
    Some([n(a), n(b), n(c), n(d)])
}
fn each(v: &Value, mut f: impl FnMut(&Value) -> Value) -> Value {
    Value::Array(list(v).iter().map(&mut f).collect())
}
fn tuple<const N: usize>(items: [Value; N]) -> Value {
    Value::Array(items.into())
}
fn scale(v: &Value) -> Answer<f64> {
    number(get(v, "scale"))
        .filter(|s| s.is_finite() && *s > 0. && *s <= 32.)
        .ok_or("scale".into())
}
struct Recorded<'a> {
    table: &'a Value,
    missing: Cell<bool>,
}
impl Measure for Recorded<'_> {
    fn size(&self, role: &str, s: &str, width: i32, wrap: bool) -> (i32, i32) {
        let s = if s.is_empty() { " " } else { s };
        for entry in list(get(self.table, "measure")) {
            if let [r, t, w, f, x, y] = list(entry)
                && string(r) == role
                && string(t) == s
                && n(w) == width.max(1)
                && n(f) == car_platform::ui::tray::fonts::measure_flags(wrap) as i32
            {
                return (n(x), n(y));
            }
        }
        self.missing.set(true);
        (0, 0)
    }
    fn metrics(&self, role: &str) -> (f64, f64) {
        let pair = get(get(self.table, "metrics"), role);
        if let [a, b] = list(pair) {
            return (number(a).unwrap_or_default(), number(b).unwrap_or_default());
        }
        self.missing.set(true);
        (0., 0.)
    }
    fn ink(&self, role: &str, s: &str) -> (i32, i32) {
        for entry in list(get(self.table, "ink")) {
            if let [r, t, x, y] = list(entry)
                && string(r) == role
                && string(t) == s
            {
                return (n(x), n(y));
            }
        }
        self.missing.set(true);
        (0, 0)
    }
}

struct Jobs {
    tables: Value,
    session: session::Session,
}
impl Surfaces for Jobs {
    fn pinned(&mut self, face: Option<&str>) {
        self.session.pinned = face.map(str::to_owned)
    }
    fn recorded(&mut self, table: &Json) {
        self.tables = value(table)
    }
    fn plan(&mut self, case: &Json, _: &dyn car_ui::measure::Measure) -> Answer<Json> {
        catch(|| {
            let task = value(case);
            let m = Recorded {
                table: &self.tables,
                missing: Cell::new(false),
            };
            let result = cases::plan(&task, &m)?;
            if m.missing.get() {
                return Err("missing surface measurement".into());
            }
            json(&result)
        })
        .unwrap_or_else(|_| Err("surface case failed".into()))
    }
    fn call(&mut self, name: &str, args: &Json, pictures: &mut Pictures) -> Answer<Json> {
        catch(|| self.session.call(name, &value(args), pictures))
            .unwrap_or_else(|_| Err("surface call failed".into()))
    }
}
pub fn asked(args: &[String]) -> Option<i32> {
    if let Some(path) = std::env::var_os(render_job::JOB).filter(|s| !s.is_empty()) {
        let out = std::env::var_os(render_job::ANSWER)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Some(run(Path::new(&path), out))
    } else if matches!(args,[k,_]|[k,_,_] if k=="--probe") {
        Some(run(Path::new(&args[1]), args.get(2).map(PathBuf::from)))
    } else {
        None
    }
}
fn run(job: &Path, out: Option<PathBuf>) -> i32 {
    let out = out.unwrap_or_else(|| {
        let mut name = job.as_os_str().to_owned();
        name.push(".out.json");
        name.into()
    });
    let mut jobs = Jobs {
        tables: Value::Null,
        session: session::Session::default(),
    };
    host::run(
        job,
        &out,
        &mut jobs,
        io::stdin().lock(),
        io::stdout().lock(),
    )
}
