//! Follow just this relay's parents. A live handle still denotes that
//! process after exit, even if a later launch has the same name. The two
//! programs' files are only looked at: held open, they would keep the app
//! from being updated for as long as this relay runs.
use super::{folder, local};
use host_proc::{
    Pin,
    trust::{Held, Print, Trust, same},
};
use std::path::PathBuf;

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

impl Tree {
    pub fn bind() -> Option<Self> {
        let server = Pin::current()?.parent()?;
        let desktop = server.parent()?;
        let app = desktop.image()?;
        let program = server.image()?;
        let root = app.parent()?;
        let name = "Antigravity.exe";
        if !same(&app, &root.join(name))
            || !same(
                &program,
                &root
                    .join("resources")
                    .join("bin")
                    .join("language_server.exe"),
            )
        {
            return None;
        }
        let usual = folder("LOCALAPPDATA")
            .or_else(|| Some(profile()?.join("AppData").join("Local")))
            .map(|p| p.join("Programs").join("Antigravity").join(name));
        let _app = if usual.is_some_and(|path| same(&app, &path)) {
            Held::running(&app, desktop.id())?
        } else {
            Trust::default().running(&app, name, "Google LLC", desktop.id())?
        };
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
