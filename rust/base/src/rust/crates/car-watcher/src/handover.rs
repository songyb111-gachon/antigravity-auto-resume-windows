//! One bounded pass for the outgoing installation. Only the watcher may use the queue.
//! No detection, dispatch, settings change or persistent watcher is started here.
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use car_machine::json::Value;
use car_machine::vocab_gen::domain_states::WATCHED;
use car_policy::plug::Guarded;
use car_store::{
    Store,
    downgrade::{Outgoing, outgoing},
};

use crate::homes::{Homes, HomesApp};
use crate::watchloop::World;

#[derive(Clone, Copy, PartialEq)]
pub enum Reader {
    Older,
    Edition,
    Stops,
    EditionStops,
}

#[allow(clippy::too_many_arguments)]
pub fn prepare(
    paths: car_config::Paths,
    project_root: &str,
    codex_home: &str,
    codex_exe: Option<&str>,
    plug: Arc<Guarded>,
    host: Arc<dyn car_control::host::Host>,
    maker: Box<dyn crate::app::EngineMaker>,
    reader: Reader,
) -> bool {
    let state = std::path::PathBuf::from(&paths.state_dir);
    let inspect = || match reader {
        Reader::Stops => Ok(Outgoing::Idle),
        _ => outgoing(&state, &crate::app::Probe, reader == Reader::Older),
    };
    let clear = match inspect() {
        Ok(Outgoing::Idle) => true,
        Ok(Outgoing::InFlight)
            if plug.held().damaged().is_none()
                && plug.edition() == car_policy::plug::Edition::Advanced =>
        {
            false
        }
        _ => return false,
    };
    if clear && reader == Reader::Edition {
        return true;
    }
    with_work(
        &state,
        reader,
        clear,
        Duration::from_secs(50),
        |store, rows, deadline| {
            let mut app = crate::cliengine::joined_app(
                paths,
                project_root,
                codex_home,
                codex_exe,
                plug,
                host,
                maker,
                false,
            );
            if app.enter_home_lock().is_err() {
                return false;
            }
            let Ok(mut engine) = app.engine(&store) else {
                return false;
            };
            let mut homes = Homes::new();
            let done = rows.iter().all(|row| {
                if Instant::now() >= deadline {
                    return false;
                }
                let Some(key) = row.get("home_key").and_then(car_machine::pyval::text) else {
                    return false;
                };
                if key.is_empty() {
                    return engine.handover(Some(row), deadline);
                }
                if !homes.runs.iter().any(|run| run.key == key) {
                    let Some((_, (path, alias))) =
                        Homes::configured(&app).into_iter().find(|(k, _)| k == key)
                    else {
                        return false;
                    };
                    let exe = app.default_codex_exe();
                    if !matches!(
                        homes.start(&mut app, &store, key, &path, &alias, exe.as_deref()),
                        Ok("watched")
                    ) {
                        return false;
                    }
                }
                homes
                    .runs
                    .iter_mut()
                    .any(|run| run.key == key && run.engine.handover(Some(row), deadline))
            });
            let done = done
                && (clear
                    || (Instant::now() < deadline
                        && engine.handover(None, deadline)
                        && matches!(inspect(), Ok(Outgoing::Idle))));
            homes.close(&mut app);
            app.exit_home_lock();
            done && Instant::now() < deadline
        },
    )
}

fn with_work(
    state: &std::path::Path,
    reader: Reader,
    clear: bool,
    budget: Duration,
    run: impl FnOnce(Rc<Store>, Vec<car_store::Row>, Instant) -> bool,
) -> bool {
    let older = reader == Reader::Older;
    match state.join(car_config::names::DATABASE).try_exists() {
        Ok(true) => {}
        Ok(false) => {
            return clear
                && (!older || Store::finish_usage_requests_at(state, &crate::app::Probe).is_ok());
        }
        Err(_) => return false,
    }
    // Validate the schema and each selected row. A queue check need not
    // revalidate all past conversations and notices before conversion.
    let mut options = car_store::Options::new(Arc::new(crate::app::Probe));
    options.check = false;
    let Ok(store) = Store::open_with(state, options) else {
        return false;
    };
    if reader != Reader::Edition && !matches!(store.removals_clear(), Ok(true)) {
        return false;
    }
    if older && store.finish_usage_requests().is_err() {
        return false;
    }
    let store = Rc::new(store);
    if reader == Reader::Edition {
        return !budget.is_zero() && run(store, Vec::new(), Instant::now() + budget);
    }
    let now = Value::Float(car_store::session::wall_clock());
    let window = Value::Float(car_engine::Options::default().unknown_reconcile_window_seconds);
    let mut count = 0;
    let Ok(rows) = store.records_where(WATCHED, None, &mut |row| {
        use car_machine::domain::states::{RecordState, held_stop};
        let field = |key: &str| row.get(key).and_then(car_machine::pyval::text);
        let state = field("state").and_then(RecordState::parse);
        let held = state != Some(RecordState::WithdrawnUnconfirmed)
            && held_stop(state, field("withdraw_reason")).is_some();
        if !held && !(older && car_scheduler::watch::fingerprinted(row)) {
            return false;
        }
        // The ordinary watcher has already stopped following these claims.
        if state == Some(RecordState::SubmissionUnknown)
            && car_machine::domain::states::still_followed(
                &Value::Object(row.clone()),
                &now,
                &window,
            ) == Ok(false)
        {
            return false;
        }
        count += 1;
        count <= 32
    }) else {
        return false;
    };
    // No digest means no authority to withdraw a person's words. Let the
    // installed watcher finish following that stop before replacing it.
    if count > 32
        || rows
            .iter()
            .any(|row| !car_scheduler::watch::fingerprinted(row))
    {
        return false;
    }
    if rows.is_empty() && clear {
        return true;
    }
    !budget.is_zero() && run(store, rows, Instant::now() + budget)
}

#[test]
fn a_slow_open_does_not_exhaust_the_queue_budget_when_nothing_is_waiting() {
    let state = std::env::temp_dir().join(format!("car-idle-history-{}", std::process::id()));
    std::fs::create_dir(&state).unwrap();
    let open = || Store::open(&state, Arc::new(crate::app::Probe)).unwrap();
    drop(open());
    car_store::session::connect(&state.join("state.sqlite")).unwrap().execute_batch(
        "WITH RECURSIVE history(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM history WHERE n<10000)
         INSERT INTO threads(thread_id,enabled) SELECT printf('00000000-0001-4000-8000-%012d',n),1 FROM history"
    ).unwrap();
    drop(open()); // Validate the entire history first.
    // No queue time left, as if validation had taken the entire allowance.
    let done = with_work(&state, Reader::Older, true, Duration::ZERO, |_, _, _| {
        panic!("no queue work")
    });
    std::fs::remove_dir_all(state).unwrap();
    assert!(done);
}
