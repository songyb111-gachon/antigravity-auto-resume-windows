//! What a built image imports, for the tests that hold a program or a core without a window to no drawing: this
//! crate's `headless_imports.rs`, car-host's `abi_exports.rs`, and the other workspace's own two.

#![allow(dead_code)] // each test file is a program of its own and uses its part of this

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// What car-platform's `ui` draws with.
const DRAWING: [&str; 7] = [
    "d2d1.dll",
    "d3d11.dll",
    "dxgi.dll",
    "dwrite.dll",
    "windowscodecs.dll",
    "dcomp.dll",
    "uiautomationcore.dll",
];

/// Holds the image at `path` to importing none of it.
pub fn draws_nothing(path: impl AsRef<Path>) {
    let path = path.as_ref();
    let imports = Image(std::fs::read(path).unwrap()).imports();
    assert!(
        imports.contains("kernel32.dll"),
        "{}: the import table was not read: {imports:?}",
        path.display()
    );
    for drawing in DRAWING {
        assert!(
            !imports.contains(drawing),
            "{} imports {drawing}",
            path.display()
        );
    }
}

/// The DLL this test reads: `CAR_CORE_DLL`, else the newest `car_core.dll` in this test's profile folder.
pub fn built_dll() -> PathBuf {
    if let Some(named) = std::env::var_os("CAR_CORE_DLL").filter(|value| !value.is_empty()) {
        return PathBuf::from(named);
    }
    let exe = std::env::current_exe().expect("the test's own path");
    let profile = exe
        .ancestors()
        .find(|folder| {
            folder.parent().and_then(Path::file_name) == Some("target".as_ref())
                || folder.join("car_core.dll").is_file()
        })
        .unwrap_or_else(|| panic!("no profile folder above {}", exe.display()));
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    let mut look = |path: PathBuf| {
        if let Ok(meta) = std::fs::metadata(&path)
            && meta.is_file()
        {
            found.push((meta.modified().expect("a modified time"), path));
        }
    };
    look(profile.join("car_core.dll"));
    look(profile.join("deps").join("car_core.dll"));
    if let Ok(units) = std::fs::read_dir(profile.join("build").join("car-host")) {
        for unit in units.flatten() {
            look(unit.path().join("out").join("car_core.dll"));
        }
    }
    found
        .into_iter()
        .max()
        .map(|(_, path)| path)
        .unwrap_or_else(|| panic!("no car_core.dll under {}", profile.display()))
}

/// An x64 image, read as the loader reads it.
struct Image(Vec<u8>);

impl Image {
    fn number(&self, at: usize, size: usize) -> usize {
        self.0[at..at + size]
            .iter()
            .rev()
            .fold(0, |sum, byte| sum << 8 | usize::from(*byte))
    }

    /// Where the header after "PE\0\0" starts.
    fn header(&self) -> usize {
        let at = self.number(0x3C, 4);
        assert_eq!(&self.0[at..at + 4], b"PE\0\0");
        at + 4
    }

    /// Where in the file the byte loaded at `rva` is.
    fn offset(&self, rva: usize) -> usize {
        let header = self.header();
        let first = header + 20 + self.number(header + 16, 2);
        (0..self.number(header + 2, 2))
            .map(|section| first + 40 * section)
            .find_map(|section| {
                let start = self.number(section + 12, 4);
                let length = self.number(section + 16, 4);
                (start..start + length)
                    .contains(&rva)
                    .then(|| rva - start + self.number(section + 20, 4))
            })
            .expect("an address in one of the image's sections")
    }

    fn name(&self, rva: usize) -> String {
        let start = self.offset(rva);
        self.0[start..]
            .iter()
            .take_while(|byte| **byte != 0)
            .map(|byte| char::from(byte.to_ascii_lowercase()))
            .collect()
    }

    /// Every DLL its import and delay-load tables name.
    fn imports(&self) -> BTreeSet<String> {
        let optional = self.header() + 20;
        assert_eq!(self.number(optional, 2), 0x20B, "an x64 image");
        let mut found = BTreeSet::new();
        // The table's place in the directory, the size of one entry, where in it the DLL's name is.
        for (table, size, name) in [(1, 20, 12), (13, 32, 4)] {
            let rva = self.number(optional + 112 + 8 * table, 4);
            if rva == 0 {
                continue;
            }
            let mut at = self.offset(rva);
            while self.number(at + name, 4) != 0 {
                found.insert(self.name(self.number(at + name, 4)));
                at += size;
            }
        }
        found
    }
}
