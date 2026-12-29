//! Follow just this relay's parents. A live handle still denotes that
//! process after exit, even if a later launch has the same name.
use super::{folder, local};
use host_proc::{
    Pin,
    trust::{Held, Trust, same},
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
    _desktop_image: Held,
    _server_image: Held,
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
        let image = if usual.is_some_and(|path| same(&app, &path)) {
            Held::running(&app, desktop.id())?
        } else {
            Trust::default().running(&app, name, "Google LLC", desktop.id())?
        };
        let language = Held::running(&program, server.id())?;
        let tree = Self {
            desktop,
            server,
            program,
            _desktop_image: image,
            _server_image: language,
        };
        tree.alive()?.then_some(tree)
    }

    pub fn alive(&self) -> Option<bool> {
        Some(self.desktop.alive()? && self.server.alive()?)
    }
}
