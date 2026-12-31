//! Seat saidcap: the log the watcher's App hands to `api::set_log` also hears the App Server reader's lines (an
//! oversize message dropped), as v0.6.26's `codex_auto_resume.codex.appserver` logger writes to the watcher's log.
//! No watcher is started; the sink is the test's own.

use std::sync::{Arc, Mutex};

#[test]
fn the_watchers_log_hears_the_app_server_readers_lines() {
    let heard: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&heard);
    car_watcher::api::set_log(Arc::new(move |line: &str| {
        into.lock().unwrap().push(line.to_owned())
    }));
    let line = "a line of 3 MB was not read: unknown";
    car_codex::appserver::said(line);
    assert_eq!(*heard.lock().unwrap(), vec![line.to_owned()]);
}
