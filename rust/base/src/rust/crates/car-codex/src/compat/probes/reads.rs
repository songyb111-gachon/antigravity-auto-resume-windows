use super::super::standing::{READ_CHECKS, UNKNOWN, failed};
use super::*;
use crate::appserver::READ_METHODS;
use std::time::{Duration, Instant};

type Verdicts = [&'static str; 2];

pub(in crate::compat) fn documented_checks(
    system: &dyn System,
    home: &str,
    backend: Option<&Backend>,
) -> Map {
    let (mut checks, absent) = inspect(home, |path| system.resolve(path));
    add(&mut checks, absent, crate::documented::on(), || {
        backend.and_then(verdicts).unwrap_or([UNKNOWN; 2])
    });
    checks
}

fn add(checks: &mut Map, absent: [bool; 2], enabled: bool, ask: impl FnOnce() -> Verdicts) {
    if !enabled {
        return;
    }
    let mut needed = absent;
    for ((db, _), want) in READ_CHECKS.into_iter().zip(&mut needed) {
        *want |= failed(checks, db);
    }
    if needed.contains(&true) {
        for (((_, read), want), result) in READ_CHECKS.into_iter().zip(needed).zip(ask()) {
            if want {
                put(checks, read, result);
            }
        }
    }
}

fn judge(document: &Value) -> Verdicts {
    let Ok(client) = crate::schema::offered(document, "ClientRequest") else {
        return [UNKNOWN; 2];
    };
    if !crate::schema::whole(&client) {
        return [UNKNOWN; 2];
    }
    let offers = |method: &str| client.iter().any(|(name, _)| name == method.as_bytes());
    let [turns, items, queue] = READ_METHODS;
    [offers(turns) && offers(items), offers(queue)].map(|yes| if yes { PASS } else { FAIL })
}

// One attempt across homes. Only an inconclusive schema expires, on demand.
const RETRY: Duration = Duration::from_secs(20 * 60);

struct Entry {
    exe: String,
    stamp: (u64, u64),
    answers: Verdicts,
    asked: Instant,
}

#[derive(Default)]
struct Cache(Vec<Entry>);

impl Cache {
    fn get(
        &mut self,
        exe: &str,
        stamp: (u64, u64),
        now: Instant,
        ask: impl FnOnce() -> Verdicts,
    ) -> Verdicts {
        if let Some(entry) = self.0.iter_mut().find(|e| e.exe == exe && e.stamp == stamp) {
            if entry.answers.contains(&UNKNOWN)
                && now.saturating_duration_since(entry.asked) >= RETRY
            {
                entry.answers = ask();
                entry.asked = now;
            }
            return entry.answers;
        }
        let answers = ask();
        if self.0.len() >= 16 {
            self.0.remove(0);
        }
        self.0.push(Entry {
            exe: exe.to_owned(),
            stamp,
            answers,
            asked: now,
        });
        answers
    }
}

pub(crate) fn verdicts(backend: &Backend) -> Option<Verdicts> {
    use crate::compat::files::stamp;
    static CACHE: std::sync::Mutex<Cache> = std::sync::Mutex::new(Cache(Vec::new()));
    let checked = backend.last_checks()?;
    let exe = &backend.codex_exe;
    if !pyval::is(checked.get("official_location")?, PASS)
        || !pyval::is(checked.get("version_runs")?, PASS)
    {
        return None;
    }
    let at = stamp(exe).ok()??;
    if checked.get("signature")?
        != &Value::Array(vec![Value::from(at.0 as i64), Value::from(at.1 as i64)])
    {
        return None;
    }
    let answers = CACHE.try_lock().ok()?.get(exe, at, Instant::now(), || {
        crate::schema::ask_schema_with(backend, judge)
            .1
            .unwrap_or([UNKNOWN; 2])
    });
    (stamp(exe).ok()?? == at).then_some(answers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_machine::compat::loads;

    #[test]
    fn only_unknown_retries_after_twenty_minutes_per_engine_stamp() {
        let mut cache = Cache::default();
        let start = Instant::now();
        let due = start + Duration::from_secs(1200);
        for n in 0..32 {
            for exe in ["one", "two"] {
                let expected = if exe == "one" {
                    [UNKNOWN; 2]
                } else {
                    [PASS; 2]
                };
                assert_eq!(cache.get(exe, (5, n), start, || expected), expected);
                assert_eq!(
                    cache.get(exe, (5, n), due - Duration::from_nanos(1), || panic!(
                        "asked again"
                    )),
                    expected
                );
                let settled = if exe == "one" { [PASS, FAIL] } else { expected };
                assert_eq!(
                    cache.get(exe, (5, n), due, || {
                        assert_eq!(exe, "one");
                        settled
                    }),
                    settled
                );
                assert_eq!(
                    cache.get(exe, (5, n), due + Duration::from_secs(86400), || panic!(
                        "definitive"
                    )),
                    settled
                );
                assert!(cache.0.len() <= 16);
            }
        }
    }

    #[test]
    fn only_failed_databases_ask_and_all_share_one_answer() {
        for mask in 0..4 {
            let mut checks = Map::new();
            for (i, (db, _)) in READ_CHECKS.iter().enumerate() {
                put(
                    &mut checks,
                    db,
                    if mask & (1 << i) != 0 { FAIL } else { PASS },
                );
            }
            let before = checks.clone();
            add(&mut checks, [false; 2], false, || panic!("disabled"));
            assert_eq!(checks, before);
            let mut asked = 0;
            let answers = [PASS, FAIL];
            add(&mut checks, [false; 2], true, || {
                asked += 1;
                answers
            });
            assert_eq!(asked, usize::from(mask != 0));
            for (i, (db, read)) in READ_CHECKS.into_iter().enumerate() {
                assert_eq!(checks[db], before[db]);
                let want = (mask & (1 << i) != 0).then(|| Value::from(answers[i]));
                assert_eq!(checks.get(read), want.as_ref());
            }
        }
        for other in [NOT_APPLICABLE, UNAVAILABLE, UNKNOWN] {
            let mut checks = Map::new();
            put(&mut checks, "history_schema", other);
            add(&mut checks, [false; 2], true, || panic!("not a failure"));
            assert_eq!(checks.len(), 1);
        }
    }

    #[test]
    fn every_read_must_be_offered_by_a_whole_client_schema() {
        assert_eq!(judge(&Value::Null), [UNKNOWN; 2]);
        let reads = [
            "thread/turns/list",
            "thread/items/list",
            "thread/queue/list",
        ];
        for missing in 0..=3 {
            let mut names = vec!["initialize", "thread/resume", "turn/start"];
            for (i, method) in reads.iter().enumerate() {
                if i != missing {
                    names.push(method);
                }
            }
            let methods = names
                .iter()
                .map(|name| name.to_string())
                .chain((0..50).map(|i| format!("other/{i}")))
                .map(|name| {
                    r#"{"properties":{"method":{"enum":["METHOD"]}}}"#.replace("METHOD", &name)
                })
                .collect::<Vec<_>>()
                .join(",");
            let schema = loads(
                &r#"{"definitions":{"ClientRequest":{"oneOf":[METHODS]}}}"#
                    .replace("METHODS", &methods),
            )
            .unwrap();
            let mut expected = [PASS; 2];
            if missing < 3 {
                expected[[0, 0, 1][missing]] = FAIL;
            }
            assert_eq!(judge(&schema), expected);
        }
    }
}

#[cfg(test)]
#[path = "missing.rs"]
mod missing;
