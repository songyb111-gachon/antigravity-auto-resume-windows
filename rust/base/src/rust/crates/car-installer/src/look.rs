//! Files the three installer entry points can observe before there is a core.
pub use crate::archive::ADVANCED_PACKAGE;
use crate::{Edition, Facts, Words};
use car_machine::json::{self, Value};
use car_platform::{
    registry::{KEY_READ, Open, Root, TYPE_DWORD, Value as Stored, WinRegistry},
    ui::{desktop, screen::Monitor},
};
use car_ui::{
    clock::{Motion, Quiet},
    theme::{Appearance, Design, SystemColours, TextSize, Theme},
};
use std::{fs, os::windows::fs::MetadataExt, path::Path};

pub(crate) fn ordinary(path: &Path, file: bool) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|m| ordinary_kind(m.file_attributes(), m.is_symlink(), file))
}

fn ordinary_kind(attributes: u32, link: bool, file: bool) -> bool {
    // symlink_metadata distinguishes name surrogates from cloud files.
    const DIRECTORY: u32 = 0x10;
    !link && (attributes & DIRECTORY == 0) == file
}

#[test]
fn synced_files_count_but_links_do_not() {
    const REPARSE: u32 = 0x400;
    const DIRECTORY: u32 = 0x10;
    assert!(ordinary_kind(REPARSE | 0x20, false, true));
    assert!(ordinary_kind(REPARSE | DIRECTORY, false, false));
    assert!(!ordinary_kind(REPARSE | DIRECTORY, false, true));
    assert!(!ordinary_kind(REPARSE | 0x20, true, true));
    assert!(!ordinary_kind(REPARSE | DIRECTORY, true, false));
}

pub fn accounts(root: &Path) -> bool {
    let dir = root.join(car_brand::names::ACCOUNTS_DIR);
    ordinary(&dir, false)
        && fs::read_dir(dir).is_ok_and(|mut list| {
            list.any(|item| {
                item.is_ok_and(|e| {
                    let p = e.path();
                    p.extension().is_some_and(|s| s.eq_ignore_ascii_case("dat"))
                        && ordinary(&p, true)
                })
            })
        })
}

pub fn edition(app: &Path) -> Edition {
    let src = app.join("src");
    if fs::read_dir(src).is_ok_and(|mut list| {
        list.any(|e| {
            e.is_ok_and(|entry| {
                entry.file_name() == ADVANCED_PACKAGE && entry.path().join("__init__.py").is_file()
            })
        })
    }) {
        Edition::Advanced
    } else {
        Edition::Standard
    }
}
fn small(file: &Path) -> Option<Vec<u8>> {
    (ordinary(file, true) && file.metadata().ok()?.len() <= 64)
        .then(|| fs::read(file).ok())
        .flatten()
}
pub fn version(app: &Path) -> String {
    crate::version(
        &fs::read_to_string(app.join(car_brand::names::MANIFEST_PATH)).unwrap_or_default(),
    )
}
/// The installation as it stands, which is all a run that is already decided needs: the Dashboard's own and a handover.
/// The records an interrupted run left are the setup program's to read, before it asks anything (`facts`).
pub fn installed(root: &Path, edition: Edition, to: String) -> Facts {
    let app = root.join(car_brand::names::APP_DIR);
    Facts {
        home: root.to_string_lossy().into_owned(),
        edition,
        version: to,
        installed: app.is_dir().then(|| self::edition(&app)),
        from: version(&app),
        ..Default::default()
    }
}
/// What is new in `version`, out of the changelog in the verified download's `docs`: in the person's language where the
/// release carries it.
pub fn notes(docs: &Path, language: &str, version: &str) -> Option<String> {
    if !docs.is_absolute() {
        return None;
    }
    let own = docs.join(format!("CHANGELOG.{language}.md"));
    let file = if language != "en" && own.is_file() {
        own
    } else {
        docs.join("CHANGELOG.md")
    };
    let text = fs::read_to_string(file).ok()?;
    crate::notes::section(text.trim_start_matches('\u{feff}'), version)
}
pub fn facts(root: &Path, edition: Edition, to: String) -> Facts {
    let app = root.join(car_brand::names::APP_DIR);
    let config = root.join(car_brand::names::STATE_DIR);
    let identity = car_platform::addremove::installation_id(root).unwrap_or_default();
    let mut facts = Facts {
        accounts: accounts(root),
        ..installed(root, edition, to)
    };
    let stamp = |dir: &Path| fs::symlink_metadata(dir).map_or(0, |m| m.creation_time());
    let kind = match facts.installed {
        Some(Edition::Standard) => "standard",
        Some(Edition::Advanced) => "advanced",
        None => "",
    };
    facts.removal_identity = format!(
        "{identity}|{}|{}|{}|{}",
        stamp(root),
        stamp(&app),
        kind,
        facts.from.trim()
    );
    const PENDING: &str = car_brand::names::INSTALLING;
    let pending = fs::read(root.join(PENDING))
        .ok()
        .and_then(|b| crate::flow::record_text(&b));
    facts.pending(
        pending.as_deref(),
        app.join(PENDING).is_file(),
        app.join(car_brand::names::MANIFEST_PATH).is_file(),
    );
    // Match install.ps1: an unfinished purge with surviving state still needs
    // edition consent. A pending install takes precedence over either removal.
    let removal = root.join(car_brand::names::REMOVING);
    if facts.interrupted.is_none()
        && ordinary(&removal, true)
        && !(config.join(car_brand::names::DATABASE).exists()
            && small(&removal)
                .and_then(|b| crate::flow::record_text(&b))
                .is_some_and(|s| s.trim() == "purge"))
    {
        facts.installed = None;
        facts.from.clear();
    }
    facts.kept(
        small(&config.join(car_brand::names::SIGN_IN_LEFT)).as_deref(),
        small(&config.join(car_brand::names::EDITION_LEFT)).as_deref(),
        config.join(car_brand::names::ADVANCED_DIR).exists(),
    );
    facts
}

pub(crate) fn interactive(
    root: &Path,
    edition: Edition,
    version: String,
    inside: Option<String>,
    args: &[&str],
    observe: impl FnOnce(&Path) -> bool,
) -> crate::Flow {
    let mut observed = facts(root, edition, version);
    observed.shortcut = observe(root);
    observed.inside = inside;
    crate::Flow::setup(observed, args)
}
pub(crate) fn shortcut(root: &Path) -> bool {
    let Some(path) = car_platform::shortcut::desktop_path() else {
        return false;
    };
    ours(root, &path, &car_platform::shortcut::SystemShell)
}
fn desktop_file(attributes: u32) -> bool {
    // Reparse files include hydrated cloud shortcuts. The shell check below
    // rejects symlinks and verifies the target before reporting ownership.
    const DIRECTORY: u32 = 0x10;
    attributes & DIRECTORY == 0
}

#[test]
fn a_hydrated_desktop_file_can_be_checked_by_the_shell() {
    const REPARSE: u32 = 0x400;
    const DIRECTORY: u32 = 0x10;
    assert!(desktop_file(REPARSE | 0x20));
    assert!(!desktop_file(REPARSE | DIRECTORY));
}

pub(crate) fn ours(root: &Path, path: &Path, shell: &dyn car_platform::shortcut::Shell) -> bool {
    !root.as_os_str().is_empty()
        && fs::symlink_metadata(path).is_ok_and(|m| desktop_file(m.file_attributes()))
        && car_platform::shortcut::inside(shell, path, root).unwrap_or(false)
}

#[derive(Default)]
pub(crate) struct Look {
    theme: String,
    design: String,
    reduce: bool,
    language: String,
}
impl Look {
    pub fn read(root: &Path) -> Self {
        let path = root.join(car_brand::names::CONFIG_PATH);
        if !path
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 4 * 1024 * 1024)
        {
            return Self::default();
        }
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(Value::Object(m)) = &json::from_str(text.trim_start_matches('\u{feff}')) else {
            return Self::default();
        };
        let word = |k: &str| match m.get(k) {
            Some(Value::Str(s)) => s.as_str().unwrap_or_default().to_string(),
            _ => String::new(),
        };
        // SettingsRemove accepts a BOM on the stored language. SoftTheme
        // deliberately ignores the appearance fields in that same file.
        if text.starts_with('\u{feff}') {
            return Self {
                language: word("interface_language"),
                ..Self::default()
            };
        }
        Self {
            theme: word("theme"),
            design: word("design"),
            reduce: m.get("reduce_motion") == Some(&Value::Bool(true)),
            language: word("interface_language"),
        }
    }
    pub fn words(&self, setup: bool) -> Words {
        Words::resolve(
            (!setup).then_some(self.language.as_str()),
            &car_platform::languages::preferred_ui_languages(),
        )
    }
    pub fn display(&self, m: &Monitor) -> (Theme, Motion, f32) {
        let reg = WinRegistry::current_user();
        let (theme, motion) = self.preferences(&reg, desktop::contrast(), desktop::animations());
        let text = TextSize::new(car_platform::registry_reads::text_size(&reg) as f32);
        (theme, motion, Self::scale(m, text))
    }

    fn preferences(
        &self,
        reg: &dyn car_platform::registry::Registry,
        colours: Option<[car_platform::ui::Colour; 7]>,
        animations: bool,
    ) -> (Theme, Motion) {
        let appearance = if let Some(
            [
                window,
                window_text,
                window_frame,
                control,
                grey_text,
                highlight,
                highlight_text,
            ],
        ) = colours
        {
            Appearance::Contrast(SystemColours {
                window,
                window_text,
                window_frame,
                control,
                grey_text,
                highlight,
                highlight_text,
            })
        } else if self.theme == "dark"
            || self.theme != "light"
                && matches!(
                    Open::read(
                        reg,
                        Root::CurrentUser,
                        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                        KEY_READ
                    )
                    .and_then(|k| k.query("AppsUseLightTheme")),
                    Ok((Stored::Int(0), TYPE_DWORD))
                )
        {
            Appearance::Dark
        } else {
            Appearance::Light
        };
        let contrast = matches!(appearance, Appearance::Contrast(_));
        let design = if contrast {
            Design::Soft
        } else {
            Design::named(&self.design).unwrap_or_default()
        };
        let motion = Motion::of(Quiet {
            reduced: self.reduce || self.design == "still",
            animations_off: !animations,
            contrast,
            ..Default::default()
        });
        (Theme::new(appearance, design, None), motion)
    }

    fn scale(m: &Monitor, text: TextSize) -> f32 {
        let work = (m.dpi.dips(m.work.w), m.dpi.dips(m.work.h));
        m.dpi.scale() * text.fitting(work, (600., 600.)).factor()
    }
}

#[test]
fn the_desktop_check_asks_only_about_this_installation_and_cannot_write() {
    use car_platform::shortcut::{Ask, DESKTOP_ENV, NoAnswer, SHORTCUT_NAME, Shell};
    assert_eq!(SHORTCUT_NAME, car_brand::names::SHORTCUT);
    assert_eq!(DESKTOP_ENV, car_brand::names::ENV_DESKTOP);
    struct Read(i32);
    impl Shell for Read {
        fn ask(&self, ask: &Ask, _: std::time::Duration) -> Result<i32, NoAnswer> {
            let Ask::Read { link, root } = ask else {
                panic!("write requested")
            };
            assert!(link.ends_with(SHORTCUT_NAME));
            assert!(root.ends_with("install"));
            Ok(self.0)
        }
    }
    let folder = crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-w4a-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let home = folder.path.join("install");
    fs::create_dir(&home).unwrap();
    let file = folder.path.join(SHORTCUT_NAME);
    assert!(!ours(&home, &file, &Read(0)));
    fs::write(&file, b"").unwrap();
    for code in [0, 1, 3, 4] {
        assert_eq!(ours(&home, &file, &Read(code)), code == 0);
    }
}
#[test]
fn the_installed_look_uses_the_same_file_size_encoding_and_types() {
    let dir = crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-w4a-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let root = &dir.path;
    fs::create_dir(root.join("config")).unwrap();
    let file = root.join("config/settings.json");
    let text =
        r#"{"theme":"dark","design":"plain","interface_language":"ko","reduce_motion":true}"#;
    fs::write(&file, text).unwrap();
    let read = Look::read(root);
    assert_eq!(
        (
            read.theme.as_str(),
            read.design.as_str(),
            read.language.as_str()
        ),
        ("dark", "plain", "ko")
    );
    assert!(read.reduce);
    fs::write(&file, format!("\u{feff}{text}")).unwrap();
    let read = Look::read(root);
    assert_eq!(read.language, "ko");
    assert!(read.theme.is_empty() && read.design.is_empty() && !read.reduce);
    fs::write(&file, r#"{"reduce_motion":"true","theme":1}"#).unwrap();
    let read = Look::read(root);
    assert!(!read.reduce && read.theme.is_empty());
    fs::write(&file, format!("{text}{}", " ".repeat(4 * 1024 * 1024))).unwrap();
    assert!(Look::read(root).theme.is_empty());
}

#[cfg(test)]
fn records(name: &str, value: &str, check: impl Fn(&crate::Flow)) {
    let dir = crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-w2c-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let root = &dir.path;
    fs::create_dir_all(root.join("config/advanced")).unwrap();
    let marked = format!("\u{feff}{value}\r\n");
    for bytes in [
        value.as_bytes().to_vec(),
        marked.as_bytes().to_vec(),
        marked.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        marked.encode_utf16().flat_map(u16::to_be_bytes).collect(),
    ] {
        fs::write(root.join("config").join(name), bytes).unwrap();
        check(&crate::Flow::setup(
            facts(root, Edition::Advanced, "2".into()),
            &[],
        ));
    }
}
#[test]
fn kept_sign_in_records() {
    records("sign-in-left.txt", "off", |f| {
        assert!(f.switches(&[]).contains(&"-SkipStartup".into()))
    });
}
#[test]
fn kept_edition_records() {
    records("edition-left.txt", "advanced", |f| {
        assert!(f.choices_come_back())
    });
}
#[test]
fn interrupted_removal_keeps_sign_in_off_but_pending_install_wins() {
    let dir = crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-w2c-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let root = &dir.path;
    fs::create_dir_all(
        root.join("app")
            .join(car_brand::names::MANIFEST_PATH)
            .parent()
            .unwrap(),
    )
    .unwrap();
    fs::create_dir(root.join("config")).unwrap();
    fs::write(
        root.join("app").join(car_brand::names::MANIFEST_PATH),
        br#"{"version":"1"}"#,
    )
    .unwrap();
    fs::write(root.join("config/sign-in-left.txt"), "off\r\n").unwrap();
    fs::write(root.join(car_brand::names::REMOVING), "").unwrap();
    let flow = || crate::Flow::setup(facts(root, Edition::Standard, "1".into()), &[]);
    assert!(!flow().upgrade());
    assert!(flow().switches(&[]).contains(&"-SkipStartup".into()));
    let pending = car_brand::names::INSTALLING;
    fs::write(root.join(pending), "standard stopped on 1").unwrap();
    assert!(!flow().upgrade());
    fs::write(root.join("app").join(pending), "").unwrap();
    assert!(flow().upgrade());
}
#[test]
fn kept_settings_pending_marker_and_installation_are_separate() {
    let folder = crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-v0629-w4a-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let root = &folder.path;
    for dir in ["app/src", "accounts", "config/advanced"] {
        fs::create_dir_all(root.join(dir)).unwrap()
    }
    assert!(!accounts(root));
    let dir = root.join("accounts");
    for file in [car_brand::names::OWNER_MARKER, "switch.intent"] {
        fs::write(dir.join(file), b"").unwrap();
    }
    fs::create_dir(dir.join("scratch-1")).unwrap();
    fs::write(dir.join("scratch-1/sample.dat"), b"").unwrap();
    fs::create_dir(dir.join("directory.dat")).unwrap();
    assert!(!accounts(root));
    fs::write(root.join("accounts/sample.DAT"), b"").unwrap();
    fs::write(root.join("config/sign-in-left.txt"), b"off\n").unwrap();
    fs::write(root.join("config/edition-left.txt"), b"advanced").unwrap();
    fs::write(
        root.join(car_brand::names::INSTALLING),
        b"first upgrade on 1",
    )
    .unwrap();
    let f = facts(root, Edition::Standard, "2".into());
    assert!(f.accounts && f.choices_left);
    assert_eq!(f.sign_in_left, Some(false));
    assert_eq!(f.installed, Some(Edition::Standard));
    assert!(f.interrupted.is_some());
    let module = root.join("app/src").join(ADVANCED_PACKAGE);
    fs::create_dir(&module).unwrap();
    fs::write(module.join("__init__.py"), b"").unwrap();
    assert_eq!(edition(&root.join("app")), Edition::Advanced);
}

#[test]
fn setup_takes_its_scale_from_the_monitor_under_the_pointer() {
    use car_platform::ui::{Pixels, dpi::Dpi, screen::Screens};
    let mut screens = Screens::default();
    for (i, dpi) in [96, 120, 144, 168, 192].into_iter().enumerate() {
        let whole = Pixels::new(i as i32 * 3200, 0, 3200, 3000);
        screens.0.push(Monitor {
            dpi: Dpi::new(dpi),
            first: i == 0,
            whole,
            work: whole,
        });
    }
    for (i, display) in [1., 1.25, 1.5, 1.75, 2.].into_iter().enumerate() {
        let pointer = Pixels::new(i as i32 * 3200 + 1, 50, 1, 1);
        let monitor = screens.of(pointer).unwrap();
        for factor in [1., 1.5, 2.25] {
            assert_eq!(
                Look::scale(monitor, TextSize::new(factor)),
                display * factor
            );
        }
    }
}

#[test]
fn interrupted_purge_still_asks_for_edition_consent_while_state_survives() {
    let dir = crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!("car-purge-{}", car_platform::random::token_hex(8).unwrap()),
    )
    .unwrap();
    let root = &dir.path;
    let package = root.join("app/src").join(ADVANCED_PACKAGE);
    fs::create_dir_all(&package).unwrap();
    fs::create_dir(root.join("config")).unwrap();
    fs::write(root.join(car_brand::names::REMOVING), "purge\r\n").unwrap();
    let db = root.join("config/state.sqlite");
    for target in [Edition::Advanced, Edition::Standard] {
        if target == Edition::Standard {
            fs::write(package.join("__init__.py"), "").unwrap();
        }
        let flow = |args: &[&str]| crate::Flow::setup(facts(root, target, "2".into()), args);
        fs::write(&db, "").unwrap();
        assert!(!flow(&[]).can_start());
        assert!(
            flow(&["-AllowEditionChange"])
                .switches(&[])
                .contains(&"-AllowEditionChange".into())
        );
        fs::remove_file(&db).unwrap();
        assert!(!flow(&[]).upgrade());
    }
}

#[test]
fn setup_and_removal_read_only_user_preferences_before_the_first_frame() {
    use car_platform::registry::{Call, FakeRegistry};
    let temp = crate::contracts::scratch("look");
    let root = &temp.path;
    fs::create_dir(root.join("config")).unwrap();
    for (settings, appearance, design, motion) in [
        ("", Appearance::Dark, Design::Soft, Motion::All),
        (
            r#"{"theme":"light","design":"classic"}"#,
            Appearance::Light,
            Design::Classic,
            Motion::All,
        ),
        (
            r#"{"theme":"dark","design":"soft"}"#,
            Appearance::Dark,
            Design::Soft,
            Motion::All,
        ),
        (
            r#"{"reduce_motion":true}"#,
            Appearance::Dark,
            Design::Soft,
            Motion::Nothing,
        ),
    ] {
        if !settings.is_empty() {
            fs::write(root.join("config/settings.json"), settings).unwrap()
        }
        for switches in [&[][..], &["-Uninstall"][..]] {
            let reg = FakeRegistry::new();
            reg.seed(
                Root::CurrentUser,
                r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                &[("AppsUseLightTheme", Stored::Int(0), TYPE_DWORD)],
            );
            let saved = reg.dump();
            let f = crate::Flow::setup(facts(root, Edition::Standard, "2".into()), switches);
            let look = Look::read(Path::new(&f.facts.home));
            let (theme, m) = look.preferences(&reg, None, true);
            assert_eq!(
                (theme.appearance(), theme.design(), m),
                (appearance, design, motion)
            );
            let colours = [theme.colour(car_ui::theme::Token::Canvas); 7];
            let (contrast, m) = look.preferences(&reg, Some(colours), true);
            assert!(contrast.is_contrast());
            assert_eq!((contrast.design(), m), (Design::Soft, Motion::Nothing));
            assert_eq!(reg.dump(), saved);
            assert!(reg.calls().iter().all(|call| matches!(
                call,
                Call::OpenKey {
                    root: Root::CurrentUser,
                    access: KEY_READ,
                    ..
                } | Call::QueryValueEx { .. }
                    | Call::Close { .. }
            )));
            assert!(
                !f.switches(switches)
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case("-Verb") || s.eq_ignore_ascii_case("RunAs"))
            );
        }
    }
}

#[test]
fn setup_uses_the_current_display_and_caps_text_at_the_work_area() {
    use car_platform::ui::{Pixels, dpi::Dpi, screen::Screens};
    let screens = Screens::now();
    let here = screens
        .of(desktop::pointer())
        .expect("display at the pointer");
    // DirectWrite uses DIPs. No system-font or sign-in DPI multiplier.
    let dots = here.dpi.dots();
    assert!(dots > 0);
    assert_eq!(Look::scale(here, TextSize::default()), dots as f32 / 96.);

    // At 150% a 600-DIP side takes 900 pixels before text enlargement.
    // The taskbar can consume either dimension. Never shrink below 100% text.
    for (width, height, pixels) in [
        (2400, 1125, 1125),
        (1350, 1800, 1350),
        (2400, 2160, 2025),
        (1024, 768, 900),
    ] {
        let monitor = Monitor {
            dpi: Dpi::new(144),
            first: false,
            whole: Pixels::new(-2400, 0, 2400, 2160),
            work: Pixels::new(-2400, 0, width, height),
        };
        let scale = Look::scale(&monitor, TextSize::new(2.25));
        assert_eq!((600. * scale).round() as i32, pixels);
    }
}
