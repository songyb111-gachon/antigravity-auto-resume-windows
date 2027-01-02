use super::*;
use Edition::{Advanced, Standard};
use Task::*;
use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

const ID: &str = "00000000000000000000000000000001";
const OTHER: &str = "00000000000000000000000000000002";

struct Case {
    home: PathBuf,
    app: PathBuf,
    site: Site,
}
fn write(path: &Path, data: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, data).unwrap();
}
fn put(path: &Path, files: &Payload) {
    for (name, data) in files {
        write(&path.join(name), data);
    }
}
fn tree(path: &Path) -> Payload {
    plug_inst::inventory(path, 64)
        .unwrap()
        .into_iter()
        .map(|p| {
            (
                p.strip_prefix(path)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .replace('\\', "/"),
                fs::read(p).unwrap(),
            )
        })
        .collect()
}

impl Case {
    fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join(r"target\scratch")
            .join(format!(
                "plugin test {} {}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
        let home = root.join("our home");
        fs::create_dir_all(&home).unwrap();
        let site = site(&home, &root.join("store").join("antigravity")).unwrap();
        let app = root.join("incoming");
        let case = Self { home, app, site };
        case.stage(Standard);
        case
    }
    fn stage(&self, edition: Edition) {
        let files = payload::payload(
            &self.home,
            &self.site.target(),
            edition,
            b"relay",
            b"stop",
            b"starter",
        )
        .unwrap();
        let plugin = self.app.join("antigravity-plugin");
        put(&plugin, &files);
        for (name, bytes) in payload::TEMPLATES {
            write(&plugin.join(name), bytes)
        }
        for (name, bytes) in files {
            if name.starts_with("skills/") {
                write(&self.app.join(name), &bytes)
            }
        }
    }
    fn run(&self, task: Task<'_>) -> Answer<()> {
        execute(&self.site, &self.home, &self.app, task, || true, || Ok(())).map(|_| ())
    }
    fn publish(&self) {
        self.run(Publish(Standard, false, ID)).unwrap();
    }
    fn check(&self) -> Answer<()> {
        self.run(Check(Some(Standard), false))
    }
}

#[test]
fn roles_and_private_answers() {
    let c = Case::new();
    let parts = aar_product::Antigravity::keeping_data_in(&c.home.join("scratch"));
    let mut machine =
        car_bin::roles::system_machine_for_app(car_watcher::api::null, Arc::new(parts));
    machine.env = Arc::new(|_| None);
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut io = Io {
        out: &mut out,
        err: &mut err,
        silent: false,
    };
    assert_eq!(
        roles().iter().map(|r| r.word).collect::<Vec<_>>(),
        [
            "plugin-check",
            "plugin-publish",
            "plugin-restore",
            "plugin-remove"
        ]
    );
    for r in roles() {
        assert_eq!((r.run)(&machine, &[], &mut io, &mut io::empty()), 2);
    }
    assert_eq!(
        (roles()[3].run)(&machine, &["foreign".into()], &mut io, &mut io::empty()),
        1
    );
    assert_eq!(out, b"usage\r\nusage\r\nusage\r\nusage\r\nhome\r\n");
    assert!(err.is_empty());
    for (action, words) in [
        ("check", "remove"),
        ("check", "standard same"),
        (
            "publish",
            "advanced change 00000000000000000000000000000002",
        ),
        ("remove", ""),
        ("restore", ID),
    ] {
        let mut args: Vec<_> = words.split_whitespace().map(str::to_owned).collect();
        assert!(parse(action, &args).is_ok());
        args.push("--force".into());
        assert!(parse(action, &args).is_err());
    }
}

#[test]
fn desktop_required_only_on_install() {
    let c = Case::new();
    let ask = |task| execute(&c.site, &c.home, &c.app, task, || false, || Ok(()));
    assert_eq!(ask(Check(Some(Standard), false)), Err("desktop"));
    assert_eq!(ask(Check(None, false)), Ok("ok"));
    assert_eq!(ask(Remove), Ok("ok"));
    assert!(!c.site.parent.exists());
    assert!(!c.site.state.exists());
    assert!(site(&c.home, &c.home.join("data")).is_err());
}

#[test]
fn holders_have_distinct_answers() {
    let mut waits = 0;
    assert_eq!(quiet(|| None, |_| waits += 1), Err("unknown"));
    assert_eq!(waits, 12);
    let mut calls = [None, None, Some(vec![])].into_iter();
    assert_eq!(quiet(|| calls.next().unwrap(), |_| {}), Ok(()));
    for (kind, word) in [
        (Kind::Antigravity, "running"),
        (Kind::Other, "held"),
        (Kind::Ours, "held"),
    ] {
        assert_eq!(quiet(|| Some(vec![kind]), |_| {}), Err(word));
    }
    let c = Case::new();
    for task in [Check(None, false), Publish(Standard, false, ID), Remove] {
        assert_eq!(
            execute(&c.site, &c.home, &c.app, task, || true, || Err("held")),
            Err("held")
        );
    }
    assert!(!c.site.state.exists());
}

#[test]
fn repair_republishes_a_missing_plugin_only_after_preflight() {
    assert_eq!(car_bin::roles::NO_CODEX, "no-antigravity");
    let c = Case::new();
    c.publish();
    let target = c.site.target();
    let expected = tree(&target);
    let saved = c.home.join("set-aside");
    fs::rename(&target, &saved).unwrap();
    let before = tree(&c.home);
    let held = execute(
        &c.site,
        &c.home,
        &c.app,
        Check(Some(Standard), false),
        || true,
        || quiet(|| Some(vec![Kind::Antigravity]), |_| {}),
    );
    assert_eq!(held, Err("running"));
    assert_eq!(tree(&c.home), before);
    assert!(!target.exists());
    c.check().unwrap();
    c.run(Publish(Standard, false, OTHER)).unwrap();
    assert_eq!(tree(&target), expected);
    c.run(Restore(OTHER)).unwrap();
    assert!(!target.exists());
    c.check().unwrap();
    c.publish();
    assert_eq!(tree(&target), expected);
}

#[test]
fn native_repair_undo_and_remove() {
    let c = Case::new();
    let p = c.site.target();
    c.check().unwrap();
    assert!(!c.site.state.exists());
    c.run(Restore(ID)).unwrap();
    c.publish();
    let first = tree(&p);
    assert_eq!(first["mcp/run_mcp.exe"], b"starter");
    assert_eq!(first["scripts/on_stop.exe"], b"stop");
    assert_eq!(first["sidecars/relay/relay.exe"], b"relay");
    assert!(first.keys().all(|k| !k.ends_with(".py")));
    c.run(Publish(Standard, false, OTHER)).unwrap();
    c.run(Restore(OTHER)).unwrap();
    assert_eq!(tree(&p), first);
    write(
        &c.app.join("antigravity-plugin/sidecars/relay/relay.exe"),
        b"new",
    );
    c.run(Publish(Standard, false, OTHER)).unwrap();
    assert_ne!(tree(&p), first);
    c.run(Restore(ID)).unwrap();
    assert_ne!(tree(&p), first);
    c.run(Restore(OTHER)).unwrap();
    c.run(Restore(OTHER)).unwrap();
    assert_eq!(tree(&p), first);
    let data = c.home.join("relay/keep");
    write(&data, b"keep");
    let foreign = c.site.parent.join("other/mine");
    write(&foreign, b"personal");
    c.run(Remove).unwrap();
    c.run(Remove).unwrap();
    assert!(!p.exists());
    assert_eq!(fs::read(data).unwrap(), b"keep");
    assert_eq!(fs::read(foreign).unwrap(), b"personal");
}

#[test]
fn edited_foreign_and_different_home() {
    let c = Case::new();
    let p = c.site.target();
    c.publish();
    let first = tree(&p);
    write(&p.join("mine"), b"user data");
    let changed = tree(&p);
    for task in [Check(Some(Standard), true), Publish(Standard, true, OTHER)] {
        assert_eq!(c.run(task), Err("edited"));
        assert_eq!(tree(&p), changed);
    }
    for (key, from, to, why) in [
        ("plugin.json", PLUGIN_NAME, "other", "foreign"),
        ("plugin.json", "0.1.4", "broken", "version"),
        ("plugin.json", "0.1.4", "0.0.9", "version"),
        ("plugin.json", "0.1.4", "2.0.0", "edited"),
    ] {
        let text = String::from_utf8(first[key].clone()).unwrap();
        write(&p.join(key), text.replace(from, to).as_bytes());
        assert_eq!(c.check(), Err(why));
    }
    let c = Case::new();
    let other = payload::payload(&c.app, &c.site.target(), Standard, b"r", b"s", b"m").unwrap();
    fs::create_dir_all(&c.site.parent).unwrap();
    fs::create_dir_all(&c.site.state).unwrap();
    c.site
        .apply(
            plug_inst::Action::Install {
                files: &other,
                force: false,
            },
            None,
        )
        .unwrap();
    let before = tree(&c.site.target());
    assert_eq!(c.check(), Err("another"));
    c.run(Check(None, false)).unwrap();
    c.run(Remove).unwrap();
    assert_eq!(tree(&c.site.target()), before);
}

#[test]
fn edition_and_payload() {
    let c = Case::new();
    c.publish();
    c.stage(Advanced);
    assert_eq!(c.check(), Err("payload"));
    assert_eq!(c.run(Check(Some(Advanced), false)), Err("edition"));
    assert_eq!(c.run(Publish(Advanced, false, OTHER)), Err("edition"));
    c.run(Publish(Advanced, true, OTHER)).unwrap();
    assert!(
        c.site
            .target()
            .join(payload::ADVANCED_PLUGIN_SKILL)
            .is_file()
    );
    c.stage(Standard);
    assert_eq!(c.check(), Err("edition"));
    write(&c.app.join("antigravity-plugin/mcp/run_mcp.exe"), b"");
    assert_eq!(c.check(), Err("payload"));
}

mod published;
mod uninstall;

#[test]
fn wrong_templates_and_busy_publisher() {
    let c = Case::new();
    for name in [
        "antigravity-plugin/hooks.json",
        "antigravity-plugin/sidecars/relay/sidecar.json",
        "antigravity-plugin/mcp_config.json",
        payload::PLUGIN_SKILL,
    ] {
        let path = c.app.join(name);
        let data = fs::read(&path).unwrap();
        write(&path, b"other");
        assert_eq!(c.check(), Err("payload"));
        write(&path, &data);
    }
    c.publish();
    use std::os::windows::fs::OpenOptionsExt;
    let _held = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(c.site.state.join("publisher.lock"))
        .unwrap();
    assert_eq!(c.run(Remove), Err("busy"));
    assert!(c.site.target().is_dir());
}

#[test]
fn only_empty_sidecar_data_goes() {
    use antigravity_plugin::{SidecarData, remove::clean_sidecar_data};
    let c = Case::new();
    let data = c.home.join("app-data");
    let path = data.join("sidecar_data").join(PLUGIN_NAME);
    fs::create_dir_all(&path).unwrap();
    assert_eq!(clean_sidecar_data(&data), SidecarData::Removed);
    write(&path.join("mine"), b"private");
    assert_eq!(clean_sidecar_data(&data), SidecarData::Left);
    assert_eq!(fs::read(path.join("mine")).unwrap(), b"private");
}

#[test]
fn restore_role_checks_the_home_and_prints_only_one_word() {
    let c = Case::new();
    c.publish();
    let data = c
        .site
        .parent
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("antigravity");
    let parts = aar_product::Antigravity::keeping_data_in(&data);
    let mut machine =
        car_bin::roles::system_machine_for_app(car_watcher::api::null, Arc::new(parts));
    let home = c.home.to_str().unwrap().to_owned();
    let configured = home.clone();
    machine.env =
        Arc::new(move |key| (key == car_bin::setup::ENV_RUNTIME_HOME).then(|| configured.clone()));
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut streams = Io {
        out: &mut out,
        err: &mut err,
        silent: false,
    };
    let args = [home.clone(), ID.into()];
    let role = roles()[2].run;
    assert_eq!(role(&machine, &args, &mut streams, &mut io::empty()), 1);
    write(&c.home.join(".owned-by-antigravity-auto-resume"), b"test");
    assert_eq!(
        role(
            &machine,
            &[format!("{home}2"), ID.into()],
            &mut streams,
            &mut io::empty()
        ),
        1
    );
    assert!(c.site.target().exists());
    assert_eq!(role(&machine, &args, &mut streams, &mut io::empty()), 0);
    assert_eq!(out, b"home\r\nhome\r\nok\r\n");
    assert!(err.is_empty());
    assert!(!c.site.target().exists());
}

#[test]
fn only_an_edited_original_moves_into_history() {
    let c = Case::new();
    let target = c.site.target();
    write(&target.join("personal"), b"keep");
    c.run(Remove).unwrap();
    assert_eq!(fs::read(target.join("personal")).unwrap(), b"keep");
    let release = payload::python(&c.home, &target, Standard).unwrap();
    put(&target, &release);
    assert_eq!(c.check(), Err("edited"));
    assert_eq!(
        execute(&c.site, &c.home, &c.app, Remove, || false, || Ok(())),
        Ok("saved")
    );
    assert!(!target.exists());
}

#[test]
fn handover_consent_does_not_authorize_an_unrelated_flag() {
    let args = |text: &str| {
        text.split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert!(car_bin::parse_setup(&args("-Force")).is_err());
    for tail in ["-Force", "-Force -AllowEditionChange"] {
        let h = car_bin::parse_setup(&args(&format!(
            "-Handover another -Edition standard {tail}"
        )))
        .unwrap();
        assert!(h.allow_edition_change);
        assert!(!h.delete_saved_accounts);
    }
}
