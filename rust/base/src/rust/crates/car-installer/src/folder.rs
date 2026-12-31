//! A new temporary directory, pinned against renaming until the child exits.
use crate::archive::Archive;
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

fn plain(name: &str) -> bool {
    name.encode_utf16().count() <= 400
        && name.split('/').all(|part| {
            if part.is_empty()
                || part.ends_with(['.', ' '])
                || part.chars().any(|c| c < ' ' || "\\:*?\"<>|".contains(c))
            {
                return false;
            }
            // Device names are reserved even with extensions.
            let stem = part
                .split('.')
                .next()
                .unwrap_or_default()
                .trim_end()
                .to_ascii_uppercase();
            !matches!(
                stem.as_str(),
                "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
            ) && !stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .is_some_and(|n| {
                    matches!(
                        n,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
        })
}

fn plain_directory(attributes: u32) -> bool {
    attributes & 0x410 == 0x10
}

fn hold(path: &Path) -> io::Result<File> {
    // LIST_DIRECTORY | READ_ATTRIBUTES, share read/write but never delete. Open the reparse
    // point itself with backup semantics. Check the handle, not the path.
    let file = OpenOptions::new()
        .access_mode(0x81)
        .share_mode(3)
        .custom_flags(0x02000000 | 0x00200000)
        .open(path)?;
    if !plain_directory(file.metadata()?.file_attributes()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

pub(crate) struct Folder {
    pub path: PathBuf,
    held: HashMap<PathBuf, File>,
    keep: bool,
}

impl Folder {
    pub fn fresh(temp: &Path, name: &str) -> Result<Self, String> {
        if !temp.is_absolute() || !plain(name) || name.contains('/') {
            return Err(crate::carrier::REFUSED.into());
        }
        let path = temp.join(name);
        let display = path.display();
        if let Err(e) = fs::create_dir(&path) {
            return Err(if e.kind() == io::ErrorKind::AlreadyExists {
                format!(
                    "This setup program stops here: {display} is already there, and it unpacks only into a folder it has just made."
                )
            } else {
                format!(
                    "This setup program stops here: {display} could not be made (Windows error {}).",
                    e.raw_os_error().unwrap_or_default()
                )
            });
        }
        let handle=hold(&path).map_err(|_|format!("This setup program stops here: the folder it made, {display}, was replaced by something else before it could be used."))?;
        Ok(Self {
            held: HashMap::from([(path.clone(), handle)]),
            path,
            keep: false,
        })
    }

    fn write(&mut self, name: &str, contents: &[u8]) -> io::Result<()> {
        let mut path = self.path.clone();
        let mut parts = name.split('/').peekable();
        while let Some(part) = parts.next() {
            if part.is_empty() {
                break;
            }
            path.push(part);
            if parts.peek().is_none() {
                return OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .share_mode(0)
                    .open(&path)?
                    .write_all(contents);
            }
            if !self.held.contains_key(&path) {
                fs::create_dir(&path)?;
                self.held.insert(path.clone(), hold(&path)?);
            }
        }
        Ok(())
    }

    pub fn unpack(
        &mut self,
        zip: &Archive<'_>,
        mut done: impl FnMut(usize, usize),
    ) -> Result<(), String> {
        let mut files = false;
        for (index, entry) in zip.entries().iter().enumerate() {
            done(index, zip.entries().len());
            let name = entry.name;
            if !plain(name.strip_suffix('/').unwrap_or(name)) {
                return Err(format!(
                    "the archive holds an entry named \"{name}\", which would not be unpacked inside its folder."
                ));
            }
            if car_platform::setup::closing() {
                return Err("the console window was closed.".into());
            }
            let contents = entry.contents().map_err(|_| crate::carrier::unreadable())?;
            self.write(name, &contents)
                .map_err(|e| format!("the archive could not be unpacked ({e})."))?;
            files |= !name.ends_with('/');
        }
        if !files {
            return Err("the archive it carries is empty.".into());
        }
        done(1, 1);
        Ok(())
    }
    pub fn leave(&mut self) {
        self.keep = true
    }
    pub fn remove(&mut self) -> bool {
        self.held.clear();
        // std on Windows uses directory-relative removal, including read-only
        // files, and does not descend through reparse points.
        self.keep = match fs::remove_dir_all(&self.path) {
            Ok(()) => true,
            Err(e) => e.kind() == io::ErrorKind::NotFound,
        };
        self.keep
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        if !self.keep {
            self.remove();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_components_are_relative_and_plain() {
        for name in [
            "",
            "/x",
            "a//b",
            "../x",
            "a/../x",
            "./x",
            "C:/x",
            r"dir\file",
            "a.",
            "a /b",
            "a:b",
            "CON.txt",
            "a/nul",
            "lpt¹.doc",
            "x?",
            "a\n",
            "a*",
            "a|",
            "x<",
            "x>",
            "x\"",
        ] {
            assert!(!plain(name), "{name}")
        }
        assert!(plain("한글/sub-dir/a.b"));
        assert!(plain(&"x".repeat(400)));
        assert!(!plain(&"x".repeat(401)));
    }
    #[test]
    fn a_junction_is_never_a_directory_to_hold() {
        const DIRECTORY: u32 = 0x10;
        const REPARSE: u32 = 0x400;
        for extra in [0, 0x20, 0x2000] {
            assert!(plain_directory(DIRECTORY | extra));
            assert!(!plain_directory(REPARSE | DIRECTORY | extra));
            assert!(!plain_directory(REPARSE | extra));
            assert!(!plain_directory(extra));
        }
    }
    #[test]
    fn taken_names_and_directory_substitution_are_refused_and_long_paths_cleaned() {
        let temp = std::env::temp_dir();
        let name = format!(
            "car-v0629-w4a-{}",
            car_platform::random::token_hex(8).unwrap()
        );
        let mut folder = Folder::fresh(&temp, &name).unwrap();
        assert!(Folder::fresh(&temp, &name).is_err());
        assert!(fs::rename(&folder.path, folder.path.with_extension("moved")).is_err());
        fs::create_dir(folder.path.join("other")).unwrap();
        assert!(folder.write("other/file", b"x").is_err());
        let deep = format!("{}tail", "long-folder/".repeat(28));
        folder.write(&deep, b"body").unwrap();
        assert_eq!(fs::read(folder.path.join(&deep)).unwrap(), b"body");
        assert!(folder.write(&deep, b"again").is_err());
        assert!(folder.remove());
        assert!(!folder.path.exists());
    }
}
