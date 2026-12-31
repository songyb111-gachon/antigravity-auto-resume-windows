//! AdvancedPage.cs AdvancedWordsCache and AdvancedWordsKey, WindowJson.cs StringsCache.Key. The page's words as this
//! installation's edition answered them last time, so that its tab is in the first frame. The file and its key are the C#
//! window's, letter for letter: either program reads what the other wrote. A file that cannot be read, or one kept for
//! anything else, is no words and no word is said of it: the tab comes with the answer.
use car_machine::{
    caught, hash,
    json::{self, Map, Options, Value},
};
use std::{
    cell::{OnceCell, RefCell},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    thread::JoinHandle,
};

const LONGEST: u64 = 4 * 1024 * 1024;

#[derive(Default)]
pub(crate) struct Kept {
    root: OnceCell<PathBuf>,
    asked: RefCell<Option<JoinHandle<Option<String>>>>,
    opened: OnceCell<Option<String>>,
}

impl Kept {
    /// The window opens in `root`. What the words are kept for is reckoned beside the first strings: it is a digest of the
    /// whole core among others.
    pub fn opens(&self, root: &Path) {
        let _ = self.root.set(root.to_owned());
        let root = root.to_owned();
        let asked = car_machine::stack::try_spawn_deep("advanced words", move || {
            caught::catch(|| opened(&root)).ok().flatten()
        });
        self.asked.replace(asked.ok());
    }
    fn key(&self, locale: &str) -> Option<(&Path, String)> {
        let opened = self
            .opened
            .get_or_init(|| self.asked.take()?.join().ok().flatten());
        let root = self.root.get()?;
        Some((root, key(root, opened.as_deref()?, locale)?))
    }
    pub fn read(&self, locale: &str) -> Option<Map> {
        let (root, key) = self.key(locale)?;
        read(root, &key)
    }
    pub fn write(&self, locale: &str, words: &Map) {
        if let Some((root, key)) = self.key(locale) {
            write(root, &key, words);
        }
    }
}

fn stamp(key: &mut String, path: &Path) -> Option<()> {
    let digest = match fs::read(path) {
        Ok(bytes) => car_brand::make_brand::base64(&hash::sha256(&bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => "-".into(),
        Err(_) => return None,
    };
    key.push_str(&format!("|{} {digest}", path.file_name()?.to_str()?));
    Some(())
}

/// The `*.json` of a folder in OrdinalIgnoreCase's order; none where there is no folder.
fn catalogs(folder: &Path) -> Option<Vec<PathBuf>> {
    let listing = match fs::read_dir(folder) {
        Ok(listing) => listing,
        Err(e) if e.kind() == ErrorKind::NotFound => return Some(vec![]),
        Err(_) => return None,
    };
    let mut found = vec![];
    for entry in listing {
        let path = entry.ok()?.path();
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            && path.is_file()
        {
            found.push(path)
        }
    }
    found.sort_by_key(|path| path.as_os_str().to_string_lossy().to_uppercase());
    Some(found)
}

fn object(bytes: &[u8]) -> Option<Map> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    json::from_slice(bytes).ok()?.into_object().ok()
}

fn text<'a>(map: &'a Map, key: &str) -> Option<&'a str> {
    match map.get(key)? {
        Value::Str(s) => s.as_str(),
        _ => None,
    }
}

/// StringsCache.Key: this installation, its Interface language and Windows' languages.
fn opened(root: &Path) -> Option<String> {
    let app = root.join(car_brand::names::APP_DIR);
    let manifest = app
        .join(car_brand::names::PLUGIN_DIR)
        .join(car_brand::names::PLUGIN_FILE);
    // The version resource of the C# window holds the numbers alone (scripts/build/make_gui.ps1).
    let named = object(&fs::read(&manifest).ok()?)?;
    let version = text(&named, "version")?.split('-').next()?;
    let folder = root.to_str()?.trim_end_matches('\\');
    let mut key = format!("3|window {version}.0|root {folder}\\");
    stamp(&mut key, &manifest)?;
    stamp(&mut key, &car_window::start::core(root))?;
    for catalog in catalogs(
        &app.join("src")
            .join(car_brand::names::PACKAGE)
            .join("locales"),
    )? {
        stamp(&mut key, &catalog)?;
    }
    let settings = match fs::read(
        root.join(car_brand::names::STATE_DIR)
            .join(car_brand::names::SETTINGS_FILE),
    ) {
        Ok(bytes) => Some(object(&bytes)?),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(_) => return None,
    };
    let preference = settings
        .as_ref()
        .and_then(|map| text(map, "interface_language"))
        .unwrap_or("system");
    key.push_str(&format!("|interface_language {preference}"));
    for name in [car_brand::names::ENV_LANG, "LC_ALL", "LC_MESSAGES", "LANG"] {
        let value = std::env::var_os(name).unwrap_or_default();
        key.push_str(&format!("|{name} {}", value.to_string_lossy()));
    }
    let languages = car_platform::languages::preferred_ui_languages().join(",");
    key.push_str("|windows ");
    key.push_str(if languages.is_empty() {
        "-"
    } else {
        &languages
    });
    Some(key)
}

/// AdvancedWordsKey: that, the language the page asks in, and every file of this edition its words are read from.
fn key(root: &Path, opened: &str, locale: &str) -> Option<String> {
    let asked = json::to_string(&Value::from(locale), &Options::wire()).ok()?;
    let mut key = format!("{opened}|advanced-words {{\"locale\":{asked}}}");
    let package = root.join(car_brand::names::APP_DIR).join("src");
    let package = package.join(car_brand::names::ADVANCED_PACKAGE);
    for file in catalogs(&package.join("locales"))? {
        stamp(&mut key, &file)?;
    }
    stamp(&mut key, &package.join("statement.py"))?;
    Some(key)
}

fn file(root: &Path) -> PathBuf {
    root.join(car_brand::names::STATE_DIR)
        .join(car_brand::names::WORDS_CACHE)
}

/// The words kept for exactly `key`.
fn read(root: &Path, key: &str) -> Option<Map> {
    let path = file(root);
    if path.metadata().ok()?.len() > LONGEST {
        return None;
    }
    let mut entry = object(&fs::read(path).ok()?)?;
    if text(&entry, "key") != Some(key) {
        return None;
    }
    let words = entry.swap_remove("words")?.into_object().ok()?;
    (!words.is_empty()).then_some(words)
}

/// In the installation's own config folder only, beside the old file and moved over it. A failure is only a miss.
fn write(root: &Path, key: &str, words: &Map) {
    let path = file(root);
    if words.is_empty()
        || !path.parent().is_some_and(Path::is_dir)
        || read(root, key).as_ref() == Some(words)
    {
        return;
    }
    let entry = Map::from_iter([
        ("key".into(), Value::from(key)),
        ("words".into(), Value::Object(words.clone())),
    ]);
    let options = Options::wire().ensure_ascii(false).separators(",", ":");
    let Ok(text) = json::to_string(&Value::Object(entry), &options) else {
        return;
    };
    let beside = path.with_file_name(format!("advanced-words-cache.{}.tmp", std::process::id()));
    if fs::write(&beside, text).is_err() || fs::rename(&beside, &path).is_err() {
        let _ = fs::remove_file(beside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Advanced;
    use car_platform::random::token_hex;
    use car_window::plug::WindowPlug;

    struct Home(PathBuf);
    impl Home {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("car-v0629-gaps-adv-{}", token_hex(8).unwrap()));
            let home = Self(root);
            home.put(
                "app/.codex-plugin/plugin.json",
                r#"{"version":"0.6.29-beta.4"}"#,
            );
            home.put("app/bin/codex-auto-resume.exe", "core");
            for (name, text) in [("zh.json", "z"), ("EN.json", "e"), ("notes.txt", "n")] {
                home.put(&format!("app/src/codex_auto_resume/locales/{name}"), text);
                home.put(
                    &format!("app/src/codex_auto_resume_advanced/locales/{name}"),
                    text,
                );
            }
            home.put("config/settings.json", r#"{"interface_language":"ko"}"#);
            home
        }
        fn put(&self, name: &str, text: &str) {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fn plug(&self) -> Advanced {
            let plug = Advanced::default();
            plug.opens(&self.0);
            plug
        }
        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(self.0.join("config"))
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn words() -> Map {
        object(r#"{"page.nav":"고급 기능","two":"a\nb \"c\""}"#.as_bytes()).unwrap()
    }

    #[test]
    fn the_key_is_the_one_the_other_program_writes() {
        let home = Home::new();
        let b64 = |text: &str| car_brand::make_brand::base64(&hash::sha256(text.as_bytes()));
        let opened = opened(&home.0).unwrap();
        let expected = format!(
            "3|window 0.6.29.0|root {}\\|plugin.json {}|codex-auto-resume.exe {}|EN.json {}|zh.json {}|interface_language ko|CODEX_AUTO_RESUME_LANG ",
            home.0.display(),
            b64(r#"{"version":"0.6.29-beta.4"}"#),
            b64("core"),
            b64("e"),
            b64("z"),
        );
        assert!(opened.starts_with(&expected), "{opened}\n{expected}");
        assert!(opened.contains("|LC_ALL ") && opened.contains("|windows "));
        assert_eq!(
            key(&home.0, &opened, "ko").unwrap(),
            format!(
                "{opened}|advanced-words {{\"locale\":\"ko\"}}|EN.json {}|zh.json {}|statement.py -",
                b64("e"),
                b64("z")
            )
        );
    }

    #[test]
    fn the_words_are_there_at_the_next_start_and_only_for_what_they_were_answered_for() {
        let home = Home::new();
        let plug = home.plug();
        assert!(plug.kept_catalog("ko").is_none());
        plug.keep_catalog("ko", &words());
        assert_eq!(home.names(), ["advanced-words-cache.json", "settings.json"]);
        assert_eq!(home.plug().kept_catalog("ko"), Some(words()));
        assert!(home.plug().kept_catalog("en").is_none());
        // Kept as it is while it says the same: no write, so the file's time stays.
        let time = || file(&home.0).metadata().unwrap().modified().unwrap();
        let before = time();
        std::thread::sleep(std::time::Duration::from_millis(30));
        home.plug().keep_catalog("ko", &words());
        assert_eq!(time(), before);
        for (name, text) in [
            ("config/settings.json", r#"{"interface_language":"en"}"#),
            ("config/settings.json", "damaged"),
            ("app/bin/codex-auto-resume.exe", "newer"),
            ("app/.codex-plugin/plugin.json", r#"{"version":"0.6.30"}"#),
            (
                "app/src/codex_auto_resume_advanced/locales/zh.json",
                "newer",
            ),
        ] {
            let path = home.0.join(name);
            let old = fs::read(&path).unwrap();
            fs::write(&path, text).unwrap();
            assert!(home.plug().kept_catalog("ko").is_none(), "{name} {text}");
            fs::write(&path, old).unwrap();
        }
        assert_eq!(home.plug().kept_catalog("ko"), Some(words()));
    }

    #[test]
    fn a_damaged_or_foreign_file_is_no_words() {
        let home = Home::new();
        let plug = home.plug();
        plug.keep_catalog("ko", &words());
        let good = fs::read_to_string(file(&home.0)).unwrap();
        assert!(good.starts_with(r#"{"key":"3|window 0.6.29.0|root "#));
        assert!(good.contains(r#""words":{"page.nav":"고급 기능","#));
        for bad in [
            "",
            "[]",
            &good[..good.len() - 3],
            &good.replace("|root", "|elsewhere"),
            &good.replace("\"words\"", "\"other\""),
            r#"{"key":3,"words":{"page.nav":"x"}}"#,
        ] {
            fs::write(file(&home.0), bad).unwrap();
            assert!(plug.kept_catalog("ko").is_none(), "{bad}");
        }
        // As .NET would write it with its byte order mark.
        fs::write(file(&home.0), format!("\u{feff}{good}")).unwrap();
        assert_eq!(plug.kept_catalog("ko"), Some(words()));
        // Never a folder made for it.
        fs::remove_dir_all(home.0.join("config")).unwrap();
        home.plug().keep_catalog("ko", &words());
        assert!(!home.0.join("config").exists());
        // A window that was never told where it opens, as the picture jobs' is.
        assert!(Advanced::default().kept_catalog("ko").is_none());
    }
}
