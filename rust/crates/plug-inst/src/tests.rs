use super::*;
use std::cell::RefCell;
use std::os::windows::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};

mod beside;
mod crashes;
mod publication;
mod updates;

const ALL: [Product; 3] = [Product::Antigravity, Product::Claude, Product::Codex];
const JSON: &[u8] = b"\xef\xbb\xbf{ // user\r\n \"enabledPlugins\" : { /*keep*/ \"other@here\": false, },\n \"n\": 2.300e+4, \"a\":[{},1],\n}\r\n";
const V1: &str = "0.1.0-alpha";
const V2: &str = "0.1.0";

struct Home(PathBuf);
impl Home {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target")
            .join("scratch")
            .join(format!(
                "집 한글 {}-{}",
                std::process::id(),
                COUNT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn site(root: &Path, product: Product) -> Site {
    let (parent, settings) = match product {
        Product::Antigravity => (r".gemini\config\plugins", None),
        Product::Claude => (
            r".claude-auto-resume\app",
            Some(root.join(r".claude\settings.json")),
        ),
        Product::Codex => (r".codex\local", None),
    };
    Site {
        parent: root.join(parent),
        settings,
        product,
        state: root.join("private"),
    }
}

fn home(p: Product) -> (Home, Site) {
    let root = Home::new();
    let s = site(&root.0, p);
    fs::create_dir_all(&s.parent).unwrap();
    fs::create_dir(&s.state).unwrap();
    if let Some(path) = &s.settings {
        fs::create_dir(path.parent().unwrap()).unwrap();
        fs::write(path, JSON).unwrap();
    }
    fs::write(s.parent.join("다른 플러그인"), b"untouched").unwrap();
    (root, s)
}

fn payload(p: Product, v: &str) -> Payload {
    use serde_json::json;
    let spec = p.spec();
    let mut files = Payload::new();
    files.insert(
        spec.descriptor.into(),
        encode(&json!({"name":spec.id,"version":v})).unwrap(),
    );
    for file in spec.required {
        files.insert(file.to_string(), b"{}".to_vec());
    }
    if let Some((path, name)) = spec.market {
        let source = if matches!(p, Product::Claude) {
            json!("./plugins/auto-resume-relay")
        } else {
            json!({"source":"local","path":"./"})
        };
        files.insert(
            path.into(),
            encode(&json!({"name":name,
            "plugins":[{"name":spec.id, "source":source}]}))
            .unwrap(),
        );
    }
    files.insert("bin/readme".into(), v.as_bytes().to_vec());
    files
}
fn install(files: &Payload) -> Action<'_> {
    Action::Install {
        files,
        force: false,
    }
}
fn force(files: &Payload) -> Action<'_> {
    Action::Install { files, force: true }
}
fn tree(path: &Path) -> Payload {
    fn collect(base: &Path, p: &Path, files: &mut Payload) {
        for item in fs::read_dir(p).unwrap() {
            let item = item.unwrap();
            let q = item.path();
            let key = q
                .strip_prefix(base)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            assert!(!fs::symlink_metadata(&q).unwrap().file_type().is_symlink());
            if item.file_type().unwrap().is_dir() {
                files.insert(format!("{key}/"), vec![]);
                collect(base, &q, files);
            } else {
                files.insert(key, fs::read(q).unwrap());
            }
        }
    }
    let mut out = Payload::new();
    collect(path, path, &mut out);
    out
}

#[test]
fn round_trip_three_products_and_long_names() {
    for p in ALL {
        let (_home, s) = home(p);
        let before = tree(&s.parent);
        let mut files = payload(p, V1);
        files.insert(format!("긴 폴더/{}", "한".repeat(200)), vec![0, 255, 0]);
        let result = s.apply(install(&files), None).unwrap();
        for (name, data) in &files {
            assert_eq!(&fs::read(s.target().join(name)).unwrap(), data);
        }
        if let Some(path) = &s.settings {
            assert_eq!(fs::read(result.settings_copy.unwrap()).unwrap(), JSON);
            let expected = std::str::from_utf8(JSON).unwrap().replace(
                "{ /*keep*/",
                "{\"auto-resume-relay@auto-resume\":true, /*keep*/",
            );
            assert_eq!(fs::read(path).unwrap(), expected.as_bytes());
        }
        let snapshot = tree(&s.parent);
        assert!(s.apply(install(&files), None).unwrap().archive.is_none());
        assert_eq!(snapshot, tree(&s.parent));
        s.apply(Action::Uninstall, None).unwrap();
        assert_eq!(before, tree(&s.parent));
        if let Some(path) = &s.settings {
            assert_eq!(fs::read(path).unwrap(), JSON);
        }
        s.apply(Action::Uninstall, None).unwrap();
    }
}

#[test]
fn changes_are_reported_and_preserved() {
    for p in ALL {
        let (_home, s) = home(p);
        let files = payload(p, V1);
        s.apply(install(&files), None).unwrap();
        fs::write(s.target().join("bin/readme"), b"edited").unwrap();
        fs::write(s.target().join("extra"), b"mine").unwrap();
        fs::remove_file(s.target().join(p.spec().descriptor)).unwrap();
        let edited = tree(&s.target());
        let error = s.apply(install(&files), None).unwrap_err().to_string();
        for name in ["bin/readme", "extra", p.spec().descriptor] {
            assert!(error.contains(name), "{error}");
        }
        assert_eq!(edited, tree(&s.target()));
        let r = s.apply(force(&files), None).unwrap();
        assert_eq!(r.changed.len(), 3);
        assert!(r.changed.contains(&"bin/readme".to_string()));
        assert_eq!(edited, tree(&r.archive.unwrap().join("previous")));
        fs::write(s.target().join("extra"), b"second edit").unwrap();
        let r = s.apply(Action::Uninstall, None).unwrap();
        assert_eq!(r.changed, ["extra"]);
        assert_eq!(
            fs::read(r.archive.unwrap().join("previous/extra")).unwrap(),
            b"second edit"
        );
    }
}

#[test]
fn foreign_and_damaged_proof_never_qualify() {
    for p in ALL {
        let (_home, s) = home(p);
        let f = payload(p, V2);
        fs::create_dir(s.target()).unwrap();
        fs::write(s.target().join("plugin.json"), &f[p.spec().descriptor]).unwrap();
        for action in [install(&f), force(&f), Action::Uninstall] {
            let before = tree(&s.parent);
            assert!(s.apply(action, None).is_err());
            assert_eq!(before, tree(&s.parent));
        }
        fs::rename(s.target(), s.parent.join("foreign")).unwrap();
        s.apply(install(&f), None).unwrap();
        let index = s.target().join(".resume-files.json");
        let mut bytes = fs::read(&index).unwrap();
        bytes.push(b' ');
        fs::write(index, bytes).unwrap();
        assert!(s.apply(force(&f), None).is_err());
        assert!(s.apply(Action::Uninstall, None).is_err());
    }
}

#[test]
fn downgrade_order_and_force() {
    for p in ALL {
        let (_home, s) = home(p);
        let f = payload(p, V1);
        s.apply(install(&f), None).unwrap();
        for v in ["0.1.0-alpha.2", "0.1.0-beta", "0.1.0-beta.10", V2, "0.10.0"] {
            s.apply(install(&payload(p, v)), None).unwrap();
        }
        let newer = tree(&s.parent);
        assert!(s.apply(install(&f), None).is_err());
        assert_eq!(newer, tree(&s.parent));
        s.apply(force(&f), None).unwrap();
        assert_eq!(
            fs::read(s.target().join("bin/readme")).unwrap(),
            V1.as_bytes()
        );
    }
}

#[test]
fn rejects_incomplete_or_escaping_payload() {
    for p in ALL {
        let (_home, s) = home(p);
        let mut f = payload(p, V2);
        f.remove(p.spec().required[0]);
        assert!(s.apply(install(&f), None).is_err());
        for path in [
            "../exit", "a//b", "c:file", "CON.txt", r"..\x", "a. ", "a/~1",
        ] {
            let mut f = payload(p, V2);
            f.insert(path.into(), vec![]);
            assert!(s.apply(install(&f), None).is_err());
        }
        assert!(!s.target().exists());
        s.apply(install(&payload(p, V2)), None).unwrap();
    }
}

#[test]
fn settings_refuse_unknown_and_keep_comments() {
    let (_home, s) = home(Product::Claude);
    let path = s.settings.as_ref().unwrap();
    let f = payload(s.product, V2);
    for bad in [
        r#"{"a":1,"\u0061":2}"#,
        "{broken",
        "{}/*",
        "null",
        "{/**/}[]",
        r#"{"enabledPlugins":[]}"#,
        r#"{"enabledPlugins":{"auto-resume-relay@auto-resume":true}}"#,
        r#"{"enabledPlugins":{"auto-resume-relay@auto-resume":false}}"#,
    ] {
        fs::write(path, bad).unwrap();
        assert!(s.apply(force(&f), None).is_err());
        assert_eq!(fs::read(path).unwrap(), bad.as_bytes());
        assert!(!s.target().exists());
    }
    for original in ["{}", "{ /*123*/ }", r#"{"x":[1,2,],"q":"//\"\\"}"#] {
        fs::write(path, original).unwrap();
        s.apply(install(&f), None).unwrap();
        s.apply(Action::Uninstall, None).unwrap();
        assert_eq!(fs::read(path).unwrap(), original.as_bytes());
    }
    fs::write(path, "{}").unwrap();
    s.apply(install(&f), None).unwrap();
    fs::write(
        path,
        r#"{"enabledPlugins":{"a":false,"auto-resume-relay@auto-resume" /*mine*/:true}}"#,
    )
    .unwrap();
    s.apply(Action::Uninstall, None).unwrap();
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        r#"{"enabledPlugins":{"a":false /*mine*/}}"#
    );
}

#[test]
fn denied_files_and_rollback() {
    let (_home, s) = home(Product::Claude);
    let f = payload(s.product, V1);
    let path = s.settings.as_ref().unwrap();
    s.apply(install(&f), None).unwrap();
    let before = tree(&s.parent);
    let held = File::options()
        .read(true)
        .share_mode(0)
        .open(s.target().join("bin/readme"))
        .unwrap();
    assert!(s.apply(install(&payload(s.product, V2)), None).is_err());
    drop(held);
    let lock = RefCell::new(None);
    let result = s.observe(Action::Uninstall, None, |step| {
        if step == "parked" {
            lock.replace(Some(
                File::options().read(true).share_mode(1).open(path).unwrap(),
            ));
        }
    });
    assert!(result.is_err());
    drop(lock);
    assert_eq!(before, tree(&s.parent));
    s.apply(Action::Uninstall, None).unwrap();
    assert_eq!(fs::read(path).unwrap(), JSON);
}

#[test]
fn no_junction_or_hard_link_escape() {
    let (root, s) = home(Product::Antigravity);
    let outside = root.0.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("mine"), b"keep").unwrap();
    let before = tree(&outside);
    let f = payload(s.product, V2);
    windows::junction(&s.target(), &outside).unwrap();
    assert!(s.apply(force(&f), None).is_err());
    assert!(s.apply(Action::Uninstall, None).is_err());
    fs::remove_dir(s.target()).unwrap();
    s.apply(install(&f), None).unwrap();
    windows::junction(&s.target().join("escape"), &outside).unwrap();
    assert!(s.apply(Action::Uninstall, None).is_err());
    fs::remove_dir(s.target().join("escape")).unwrap();
    fs::hard_link(outside.join("mine"), s.target().join("hard")).unwrap();
    assert!(s.apply(force(&f), None).is_err());
    fs::remove_file(s.target().join("hard")).unwrap();
    s.apply(Action::Uninstall, None).unwrap();
    assert_eq!(before, tree(&outside));
}

#[test]
fn settings_modified_before_publication_and_busy_lock() {
    let (_home, s) = home(Product::Claude);
    let files = payload(s.product, V1);
    let path = s.settings.as_ref().unwrap();
    let foreign = br#"{"later":true}"#;
    let result = s.observe(install(&files), None, |ev| {
        if ev == "armed" {
            assert!(s.apply(Action::Uninstall, None).is_err());
        }
        if ev == "published" {
            fs::write(path, foreign).unwrap();
        }
    });
    assert!(result.is_err());
    assert!(!s.target().exists());
    assert_eq!(fs::read(path).unwrap(), foreign);
    s.apply(install(&files), None).unwrap();
    let disabled = br#"{"enabledPlugins":{"auto-resume-relay@auto-resume":false}}"#;
    fs::write(path, disabled).unwrap();
    assert!(s.apply(force(&files), None).is_err());
    s.apply(Action::Uninstall, None).unwrap();
    assert_eq!(fs::read(path).unwrap(), disabled);
}

#[test]
fn refuses_hard_links_in_settings_or_plugin() {
    let (root, s) = home(Product::Claude);
    let path = s.settings.as_ref().unwrap();
    let link = root.0.join("other");
    let f = payload(s.product, V1);
    fs::hard_link(path, &link).unwrap();
    assert!(s.apply(install(&f), None).is_err());
    assert_eq!(fs::read(&link).unwrap(), JSON);
    fs::remove_file(&link).unwrap();
    s.apply(install(&f), None).unwrap();
    fs::hard_link(s.target().join("bin/readme"), &link).unwrap();
    assert!(s.apply(Action::Uninstall, None).is_err());
    fs::remove_file(&link).unwrap();
    s.apply(Action::Uninstall, None).unwrap();
}

#[test]
#[ignore = "requires Windows symlink creation privilege"]
fn symlink_directory_is_never_a_parent() {
    linked_parent(false);
}

#[test]
fn junction_directory_is_never_a_parent() {
    linked_parent(true);
}

fn linked_parent(junction: bool) {
    let (root, mut s) = home(Product::Antigravity);
    let link = root.0.join("symbolic");
    if junction {
        windows::junction(&link, &s.parent).unwrap();
    } else {
        std::os::windows::fs::symlink_dir(&s.parent, &link).unwrap();
    }
    let before = tree(&s.parent);
    fs::write(s.parent.join("plain.exe"), b"file").unwrap();
    assert!(pin_program(&link.join("plain.exe")).is_err());
    fs::remove_file(s.parent.join("plain.exe")).unwrap();
    let original = std::mem::replace(&mut s.parent, link.clone());
    let f = payload(s.product, V2);
    assert!(s.apply(force(&f), None).is_err());
    assert_eq!(tree(&original), before);
    fs::remove_dir(link).unwrap();
    s.parent = original;
    s.apply(install(&f), None).unwrap();
}

#[test]
fn marketplace_source_stays_local() {
    let (_home, s) = home(Product::Codex);
    let good = payload(s.product, V2);
    let mut f = good.clone();
    let key = ".agents/plugins/marketplace.json";
    let mut row: serde_json::Value = decode(&f[key]).unwrap();
    row["plugins"][0]["source"]["path"] = "./../outside".into();
    f.insert(key.into(), encode(&row).unwrap());
    assert!(s.apply(force(&f), None).is_err());
    assert!(!s.target().exists());
    s.apply(install(&good), None).unwrap();
}

#[test]
fn payload_hash_and_ownership_mark_are_checked() {
    assert_eq!(
        windows::digest(b"abc").unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let (_root, s) = home(Product::Claude);
    let files = payload(s.product, V2);
    s.apply(install(&files), None).unwrap();
    let marker = s.target().join(package::MARK);
    let original = fs::read(&marker).unwrap();
    fs::write(&marker, b"other product").unwrap();
    let before = tree(&s.parent);
    assert!(s.apply(force(&files), None).is_err());
    assert!(s.apply(Action::Uninstall, None).is_err());
    assert_eq!(before, tree(&s.parent));
    fs::write(marker, original).unwrap();
    s.apply(Action::Uninstall, None).unwrap();
}

#[test]
fn settings_created_and_depth_bounded() {
    let (_root, s) = home(Product::Claude);
    let files = payload(s.product, V2);
    let path = s.settings.as_ref().unwrap();
    let deep = format!("{{\"a\":{}0{}}}", "[".repeat(50), "]".repeat(50));
    fs::write(path, &deep).unwrap();
    assert!(s.apply(install(&files), None).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), deep);
    fs::remove_file(path).unwrap();
    let result = s.apply(install(&files), None).unwrap();
    assert!(result.settings_copy.is_none());
    assert_eq!(
        fs::read_to_string(path).unwrap(),
        r#"{"enabledPlugins":{"auto-resume-relay@auto-resume":true}}"#
    );
    s.apply(Action::Uninstall, None).unwrap();
    assert_eq!(fs::read(path).unwrap(), b"{}");
}
