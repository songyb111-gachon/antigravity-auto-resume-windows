//! The interactive carrier owns the archive across retries.
use super::*;

pub(super) fn relaunch(
    inside: bool,
    outside: bool,
    args: &[String],
    start: impl FnOnce(&str) -> bool,
) -> bool {
    if inside && !outside {
        let mut line = cmdline::quote_all(args);
        if !line.is_empty() {
            line.push(' ')
        }
        line.push_str("--outside");
        return start(&line);
    }
    false
}

pub fn setup(archive: Carried<'static>, args: Vec<String>, outside: bool) -> i32 {
    let host = kernel::host_app(None, None);
    if relaunch(host.family.is_some(), outside, &args, desktop::outside) {
        return 0;
    }
    let Ok(zip) = archive.bytes.archive() else {
        car_platform::setup::tell(&format!(
            "This setup program stops here: {}",
            carrier::unreadable()
        ));
        return carrier::NOT_UNPACKED;
    };
    let root = carrier::home();
    let mut flow = look::interactive(
        &root,
        zip.edition(),
        zip.version(),
        host.app,
        &refs(&args),
        look::shortcut,
    );
    let words = Look::read(&root).words(true);
    if flow.upgrade() && flow.mode == crate::Mode::Install && !flow.maintaining {
        flow.notes = zip.notes(words.0);
    }
    let result = repeatable(Window::new(flow, words), move |answered, updates| {
        let args = answered.switches(&refs(&args));
        archive.logged(answered.confirmation(), &args, &mut |d| updates.tell(d))
    });
    match result {
        Ok(done) => {
            if done.dashboard {
                dashboard::open(&root, None);
            }
            done.code.unwrap_or(crate::CANCELLED)
        }
        Err(_) => carrier::NOT_STARTED,
    }
}

fn refs(words: &[String]) -> Vec<&str> {
    words.iter().map(String::as_str).collect()
}
#[test]
fn a_live_packaged_ancestor_relaunches_the_window_once() {
    use std::collections::HashMap;
    const FAMILY: &str = "ExampleApp_123456789abcd";
    let packaged = || Some(FAMILY.to_string());
    let mut table = HashMap::from([
        (3, (2, 30, None)),
        (2, (1, 20, None)),
        (1, (0, 10, packaged())),
    ]);
    let host = kernel::host_verdict(3, &table, None);
    assert_eq!(host.family, packaged());
    assert_eq!(host.app.as_deref(), Some("ExampleApp"));
    for row in [
        (0, 10, None),
        (0, 31, packaged()),
        (0, 0, packaged()),
        (2, 10, None),
    ] {
        table.insert(1, row);
        assert_eq!(kernel::decide_host(3, &table), None);
    }
    let mut table: HashMap<_, _> = (0..=33).map(|n| (n, (n + 1, 1, None))).collect();
    table.insert(33, (0, 1, packaged()));
    assert_eq!(kernel::decide_host(0, &table), None);
    assert_eq!(kernel::decide_host(1, &table), packaged());
    let args = ["-PluginName".into(), "sample".into()];
    assert!(!relaunch(false, false, &args, |_| panic!()));
    assert!(!relaunch(true, true, &args, |_| panic!()));
    for allowed in [false, true] {
        assert_eq!(
            relaunch(true, false, &args, |line| {
                assert_eq!(line, r#""-PluginName" "sample" --outside"#);
                allowed
            }),
            allowed
        );
    }
}
