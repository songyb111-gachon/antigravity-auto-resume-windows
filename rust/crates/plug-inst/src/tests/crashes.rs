use super::*;
use std::env;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

struct Owned(Child);
impl Owned {
    fn stop(&mut self) {
        if self.0.try_wait().unwrap().is_none() {
            self.0.kill().unwrap();
            self.0.wait().unwrap();
        }
    }
    fn ready(&mut self, signal: &Path) {
        let start = Instant::now();
        while !signal.exists() {
            assert!(
                self.0.try_wait().unwrap().is_none(),
                "child exited before cut"
            );
            assert!(start.elapsed() < Duration::from_secs(15), "no child signal");
            sleep(Duration::from_millis(10));
        }
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        self.stop();
    }
}

fn child(exe: &Path, root: &Path, mode: &str, cut: usize) -> Owned {
    let signal = root.join("ready");
    if signal.exists() {
        fs::remove_file(&signal).unwrap();
    }
    let mut cmd = Command::new(exe);
    cmd.creation_flags(0x08000000)
        .args(["--exact", "tests::crashes::worker", "--nocapture"])
        .env("PLUG_TEST_HOME", root)
        .env("PLUG_TEST_CASE", mode)
        .env("PLUG_TEST_STEP", cut.to_string())
        .stdin(Stdio::null());
    let mut kid = Owned(cmd.spawn().unwrap());
    kid.ready(&signal);
    kid
}

#[test]
fn worker() {
    let Some(home) = env::var_os("PLUG_TEST_HOME") else {
        return;
    };
    let root = PathBuf::from(home);
    assert_eq!(
        root.parent().unwrap(),
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target")
            .join("scratch")
    );
    assert!(
        root.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("집 한글 ")
    );
    let mode = env::var("PLUG_TEST_CASE").unwrap();
    let cut: usize = env::var("PLUG_TEST_STEP").unwrap().parse().unwrap();
    let pause = || {
        fs::write(root.join("ready"), b"").unwrap();
        sleep(Duration::from_secs(22));
        panic!("parent did not cut");
    };
    if mode == "helper" {
        pause();
    }
    let s = site(&root, Product::Claude);
    let files = payload(s.product, V2);
    let count = std::cell::Cell::new(0);
    let action = if mode == "remove" {
        Action::Uninstall
    } else {
        install(&files)
    };
    s.observe(action, None, |_| {
        count.set(count.get() + 1);
        if count.get() == cut {
            pause();
        }
    })
    .unwrap();
    panic!("missed cut");
}

fn kill(root: &Home, mode: &str, n: usize) {
    let mut kid = child(&env::current_exe().unwrap(), &root.0, mode, n);
    kid.stop();
}

fn exercise(mode: &str) {
    let p = Product::Claude;
    let initial = payload(p, V1);
    let files = payload(p, V2);
    let setup = || {
        let (root, s) = home(p);
        if mode != "install" {
            s.apply(install(&initial), None).unwrap();
        }
        (root, s)
    };
    let action = || {
        if mode == "remove" {
            Action::Uninstall
        } else {
            install(&files)
        }
    };
    let (reference, expected) = setup();
    let events = RefCell::new(Vec::new());
    expected
        .observe(action(), None, |e| events.borrow_mut().push(e.to_string()))
        .unwrap();
    for n in 1..=events.borrow().len() {
        let (root, s) = setup();
        kill(&root, mode, n);
        s.apply(action(), None).unwrap();
        assert_eq!(
            fs::read(s.settings.as_ref().unwrap()).unwrap(),
            fs::read(expected.settings.as_ref().unwrap()).unwrap()
        );
        // Site-bound ownership metadata differs across the two made-up homes.
        let mut actual = tree(&s.parent);
        let mut wanted = tree(&expected.parent);
        for t in [&mut actual, &mut wanted] {
            t.retain(|k, _| !(k.ends_with(package::MARK) || k.ends_with(".resume-files.json")));
        }
        assert_eq!(actual, wanted, "cut {n}");
        if mode != "remove" {
            assert!(
                package::inspect(&s, &s.target())
                    .unwrap()
                    .unwrap()
                    .changed
                    .is_empty()
            );
        }
        assert!(!s.state.join("active").exists());
    }
    drop(reference);
}

#[test]
fn cut_install() {
    exercise("install");
}
#[test]
fn cut_update() {
    exercise("update");
}
#[test]
fn cut_uninstall() {
    exercise("remove");
}

#[test]
fn cut_the_rollback_itself() {
    for n in 1..=2 {
        let (root, s) = home(Product::Claude);
        let f = payload(s.product, V2);
        // Five files, draft, staged, copied, prepared, planned, armed, published.
        kill(&root, "install", f.len() + 7);
        assert!(s.target().exists());
        kill(&root, "install", n);
        s.apply(install(&f), None).unwrap();
        s.apply(Action::Uninstall, None).unwrap();
        assert_eq!(fs::read(s.settings.unwrap()).unwrap(), JSON);
    }
}

#[test]
fn running_helper_path_birth_and_exit() {
    let (root, s) = home(Product::Codex);
    let mut old = payload(s.product, V1);
    let name = s.product.spec().helper;
    let exe = env::current_exe().unwrap();
    old.insert(name.into(), fs::read(&exe).unwrap());
    s.apply(install(&old), None).unwrap();
    let expected = s.target().join(name);
    let other = root.0.join(name);
    fs::copy(&exe, &other).unwrap();
    let mut wrong = child(&other, &root.0, "helper", 0);
    let pid = wrong.0.id();
    let info = Helper {
        pid,
        created: creation_time(pid, &other).unwrap(),
    };
    let new = payload(s.product, V2);
    assert!(s.apply(install(&new), Some(info)).is_err());
    assert!(wrong.0.try_wait().unwrap().is_none());
    wrong.stop();
    let mut right = child(&expected, &root.0, "helper", 0);
    let pid = right.0.id();
    let created = creation_time(pid, &expected).unwrap();
    assert!(
        s.apply(
            install(&new),
            Some(Helper {
                pid,
                created: created + 1
            })
        )
        .is_err()
    );
    assert!(right.0.try_wait().unwrap().is_none());
    let release = RefCell::new(None);
    let result = s.observe(install(&new), Some(Helper { pid, created }), |event| {
        if event == "stopped" {
            // A virus scanner may still read the program that has just ended.
            let held = (0..200)
                .find_map(|_| {
                    let held = File::options().read(true).share_mode(0).open(&expected);
                    held.inspect_err(|_| sleep(Duration::from_millis(50))).ok()
                })
                .unwrap();
            release.replace(Some(std::thread::spawn(move || {
                sleep(Duration::from_secs(2));
                drop(held);
            })));
        }
    });
    release.into_inner().unwrap().join().unwrap();
    result.unwrap();
    assert!(right.0.try_wait().unwrap().is_some());
    assert_eq!(
        fs::read(s.target().join("bin/readme")).unwrap(),
        V2.as_bytes()
    );
}

#[test]
fn generated_histories_keep_foreign_bytes() {
    // Check each edit while it is live or in the newest backup. Older copies
    // expire after two more publications.
    for mut seed in [39u32, 853, 20261229] {
        let (root, s) = home(Product::Claude);
        let path = s.settings.as_ref().unwrap();
        let low = payload(s.product, V1);
        let high = payload(s.product, V2);
        let mut edit = None;
        let mut kinds = std::collections::BTreeSet::new();
        let mut operations = Vec::from([0, 1, 2, 3, 4, 5]);
        for _ in 0..12 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            operations.push((seed >> 16) % 6);
        }
        for (step, op) in operations.into_iter().enumerate() {
            kinds.insert(op);
            match op {
                0 => {
                    s.apply(force(&low), None).unwrap();
                }
                1 => {
                    if edit.is_some() {
                        assert!(s.apply(install(&high), None).is_err());
                    } else {
                        s.apply(install(&high), None).unwrap();
                    }
                }
                2 => {
                    let mode = if s.target().exists() {
                        "remove"
                    } else {
                        "install"
                    };
                    kill(
                        &root,
                        mode,
                        if mode == "remove" { 6 } else { high.len() + 7 },
                    );
                    // Complete recovery even when the next desired release differs.
                    s.apply(force(&high), None).unwrap();
                }
                3 => {
                    s.apply(force(&low), None).unwrap();
                }
                4 => {
                    if !s.target().exists() {
                        s.apply(install(&low), None).unwrap();
                    }
                    let bytes = format!("person {seed} {step}").into_bytes();
                    fs::write(s.target().join(format!("local-{step}")), &bytes).unwrap();
                    edit = Some((format!("local-{step}"), bytes));
                }
                _ => {
                    s.apply(Action::Uninstall, None).unwrap();
                }
            }
            if let Some((name, bytes)) = &edit {
                assert!(tree(&root.0).values().any(|v| v == bytes));
                if !s.target().join(name).exists() {
                    edit = None;
                }
            }
            assert_eq!(
                fs::read(s.parent.join("다른 플러그인")).unwrap(),
                b"untouched"
            );
            let data = fs::read_to_string(path).unwrap();
            assert!(data.contains("/*keep*/ \"other@here\": false"));
        }
        assert_eq!(kinds.len(), 6);
        s.apply(Action::Uninstall, None).unwrap();
        assert_eq!(fs::read(path).unwrap(), JSON);
        s.apply(install(&low), None).unwrap();
    }
}
