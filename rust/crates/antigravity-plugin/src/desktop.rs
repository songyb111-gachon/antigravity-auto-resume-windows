//! Follow just this relay's parents. A live handle still denotes that
//! process after exit, even if a later launch has the same name. The two
//! programs' files are only looked at: held open, they would keep the app
//! from being updated for as long as this relay runs.
use super::{folder, local};
use host_proc::{
    Pin,
    trust::{Held, Print, Trust, same},
};
use std::path::{Path, PathBuf};

fn profile() -> Option<PathBuf> {
    folder("USERPROFILE").or_else(|| folder("HOME"))
}

pub fn data() -> Option<PathBuf> {
    folder("ANTIGRAVITY_HOME")
        .or_else(|| Some(profile()?.join(".gemini").join("antigravity")))
        .filter(|path| local(path))
}

pub struct Tree {
    desktop: Pin,
    server: Pin,
    pub program: PathBuf,
    print: Print,
}

const APP: &str = "Antigravity.exe";

/// Only the usual installation can be held without asking the signature provider.
fn checked_desktop<T>(
    app: &Path,
    program: &Path,
    usual: Option<&Path>,
    hold: impl FnOnce() -> Option<T>,
    signed: impl FnOnce() -> Option<T>,
) -> Option<T> {
    let root = app.parent()?;
    if !same(app, &root.join(APP))
        || !same(
            program,
            &root
                .join("resources")
                .join("bin")
                .join("language_server.exe"),
        )
    {
        return None;
    }
    if usual.is_some_and(|path| same(app, path)) {
        hold()
    } else {
        signed()
    }
}

impl Tree {
    pub fn bind() -> Option<Self> {
        let server = Pin::current()?.parent()?;
        let desktop = server.parent()?;
        let app = desktop.image()?;
        let program = server.image()?;
        let usual = folder("LOCALAPPDATA")
            .or_else(|| Some(profile()?.join("AppData").join("Local")))
            .map(|p| p.join("Programs").join("Antigravity").join(APP));
        let _app = checked_desktop(
            &app,
            &program,
            usual.as_deref(),
            || Held::running(&app, desktop.id()),
            || Trust::default().running(&app, APP, "Google LLC", desktop.id()),
        )?;
        let language = Held::running(&program, server.id())?;
        let tree = Self {
            desktop,
            server,
            program,
            print: language.print(),
        };
        tree.alive()?.then_some(tree)
    }

    pub fn alive(&self) -> Option<bool> {
        Some(self.desktop.alive()? && self.server.alive()?)
    }

    /// Whether the language server's file is still the one that runs. An update can replace it under a running app.
    pub fn unchanged(&self) -> Option<bool> {
        self.print.still(&self.program)
    }
}

#[test]
fn only_the_usual_pair_can_skip_the_signature_check() {
    let usual = Path::new(r"D:\sample\Programs\Antigravity\Antigravity.exe");
    let app = Path::new(r"d:\sample\programs\antigravity\antigravity.exe");
    let server = Path::new(r"d:\sample\programs\antigravity\resources\bin\language_server.exe");
    let other = Path::new(r"D:\custom\Antigravity.exe");
    let custom = Path::new(r"d:\custom\resources\bin\language_server.exe");
    let unexpected = || -> Option<&Path> { panic!("wrong installation") };
    assert_eq!(
        checked_desktop(app, server, Some(usual), || Some(server), unexpected),
        Some(server)
    );
    for answer in [Some(custom), None] {
        assert_eq!(
            checked_desktop(other, custom, Some(usual), unexpected, || answer),
            answer
        );
    }
    assert_eq!(
        checked_desktop(other, server, Some(usual), unexpected, unexpected),
        None
    );
}
