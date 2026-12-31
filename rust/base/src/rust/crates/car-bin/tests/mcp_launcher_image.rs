//! The MCP launcher's image (seat gate2twin, the Rust twins of the checks D18 dropped from v0.6.26's own tests): what the
//! tag's tests/test_reproducible.py VersionResourceTests read from `codex-auto-resume-mcp.exe` through Windows - the
//! manifest's version, product and publisher, the copyright and "Codex Auto Resume MCP launcher" - and what its
//! tests/test_edition_window.py read from its optional header: a console program (IMAGE_SUBSYSTEM_WINDOWS_CUI, 3), as a
//! launcher over stdio must be. Read here from cargo's own build of the binary, parsed by hand from the PE image (no
//! Windows call: D3); tests/test_rust_launcher_twins.py reads the release build through FileVersionInfo as the tag did.

use std::collections::BTreeMap;

fn image() -> Vec<u8> {
    std::fs::read(env!("CARGO_BIN_EXE_codex-auto-resume-mcp")).expect("the built MCP launcher")
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

fn usize_at(data: &[u8], at: usize) -> usize {
    usize::try_from(u32_at(data, at)).expect("32 bits fit")
}

struct Pe<'a> {
    data: &'a [u8],
    optional: usize,
    sections: Vec<(usize, usize, usize, usize)>,
}

impl<'a> Pe<'a> {
    fn read(data: &'a [u8]) -> Pe<'a> {
        assert_eq!(&data[..2], b"MZ");
        let header = usize_at(data, 0x3C);
        assert_eq!(&data[header..header + 4], b"PE\0\0");
        let count = usize::from(u16_at(data, header + 6));
        let optional_size = usize::from(u16_at(data, header + 20));
        let optional = header + 24;
        assert_eq!(u16_at(data, optional), 0x20B, "a PE32+ image");
        let table = optional + optional_size;
        let sections = (0..count)
            .map(|index| {
                let at = table + 40 * index;
                (
                    usize_at(data, at + 12),
                    usize_at(data, at + 8),
                    usize_at(data, at + 20),
                    usize_at(data, at + 16),
                )
            })
            .collect();
        Pe {
            data,
            optional,
            sections,
        }
    }

    fn subsystem(&self) -> u16 {
        u16_at(self.data, self.optional + 68)
    }

    fn offset(&self, rva: usize) -> usize {
        self.sections
            .iter()
            .find(|(address, size, _, raw)| rva >= *address && rva < address + (*size).max(*raw))
            .map(|(address, _, pointer, _)| rva - address + pointer)
            .expect("an address inside a section")
    }

    /// The data of resource `kind`, first name, first language - or None where the image has no such resource.
    fn resource(&self, kind: u32) -> Option<&'a [u8]> {
        // IMAGE_DIRECTORY_ENTRY_RESOURCE is data directory 2 of the PE32+ optional header (at 112).
        let directory = self.optional + 112 + 8 * 2;
        let rva = usize_at(self.data, directory);
        if rva == 0 {
            return None;
        }
        let base = self.offset(rva);
        let entries = |table: usize| {
            let at = base + table;
            let count =
                usize::from(u16_at(self.data, at + 12)) + usize::from(u16_at(self.data, at + 14));
            (0..count)
                .map(|index| {
                    let entry = at + 16 + 8 * index;
                    (u32_at(self.data, entry), u32_at(self.data, entry + 4))
                })
                .collect::<Vec<_>>()
        };
        let below = |offset: u32| usize::try_from(offset & 0x7FFF_FFFF).expect("31 bits fit");
        let (_, names) = entries(0).into_iter().find(|(id, _)| *id == kind)?;
        let (_, languages) = *entries(below(names)).first()?;
        let (_, data) = *entries(below(languages)).first()?;
        assert_eq!(languages & 0x8000_0000, 0x8000_0000, "a language table");
        assert_eq!(data & 0x8000_0000, 0, "a data entry");
        let entry = base + below(data);
        let start = self.offset(usize_at(self.data, entry));
        Some(&self.data[start..start + usize_at(self.data, entry + 4)])
    }
}

struct Node<'a> {
    key: String,
    kind: u16,
    value: &'a [u8],
    value_length: usize,
    children: Vec<Node<'a>>,
}

fn aligned(at: usize) -> usize {
    (at + 3) & !3
}

/// One VS_VERSIONINFO node at `at` and everything under it.
fn node(data: &[u8], at: usize) -> Node<'_> {
    let length = usize::from(u16_at(data, at));
    let value_length = usize::from(u16_at(data, at + 2));
    let kind = u16_at(data, at + 4);
    let mut cursor = at + 6;
    let mut units = Vec::new();
    loop {
        let unit = u16_at(data, cursor);
        cursor += 2;
        if unit == 0 {
            break;
        }
        units.push(unit);
    }
    let key = String::from_utf16(&units).expect("a UTF-16 key");
    let value_start = aligned(cursor);
    let value_bytes = if kind == 1 {
        value_length * 2
    } else {
        value_length
    };
    let value = &data[value_start..value_start + value_bytes];
    let mut children = Vec::new();
    let mut child = aligned(value_start + value_bytes);
    while child < at + length {
        let next = node(data, child);
        let size = usize::from(u16_at(data, child));
        assert!(size > 0, "a node of no length");
        children.push(next);
        child = aligned(child + size);
    }
    Node {
        key,
        kind,
        value,
        value_length,
        children,
    }
}

fn text(value: &[u8]) -> String {
    let units: Vec<u16> = value
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16(&units).expect("UTF-16 text")
}

struct Version {
    fixed: Vec<u32>,
    strings: BTreeMap<String, String>,
    translation: Vec<u8>,
}

fn version_of(data: &[u8]) -> Option<Version> {
    let root = node(Pe::read(data).resource(16)?, 0);
    assert_eq!(root.key, "VS_VERSION_INFO");
    assert_eq!(
        (root.kind, root.value_length),
        (0, 52),
        "a VS_FIXEDFILEINFO"
    );
    let fixed = root
        .value
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_le_bytes(*word))
        .collect();
    let mut strings = BTreeMap::new();
    let mut translation = Vec::new();
    for child in &root.children {
        match child.key.as_str() {
            "StringFileInfo" => {
                for table in &child.children {
                    for string in &table.children {
                        assert_eq!(string.kind, 1, "a text value");
                        strings.insert(string.key.clone(), text(string.value));
                    }
                }
            }
            "VarFileInfo" => translation = child.children[0].value.to_vec(),
            other => panic!("an unknown block {other}"),
        }
    }
    Some(Version {
        fixed,
        strings,
        translation,
    })
}

/// The three fields the tag's test read from `.codex-plugin/plugin.json`, read here on their own.
fn manifest() -> (String, String, String) {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../.codex-plugin/plugin.json"
    );
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("plugin.json")).expect("JSON");
    let field = |pointer: &str| {
        manifest
            .pointer(pointer)
            .and_then(|value| value.as_str())
            .expect(pointer)
            .to_owned()
    };
    (
        field("/version"),
        field("/author/name"),
        field("/interface/displayName"),
    )
}

#[test]
fn the_launcher_is_a_console_program() {
    // IMAGE_SUBSYSTEM_WINDOWS_CUI: Codex speaks to it over stdio and starts it windowless (the tag's [2, 2, 3]).
    assert_eq!(Pe::read(&image()).subsystem(), 3);
}

#[test]
fn every_field_a_person_reads_comes_from_the_manifest() {
    let (version, publisher, product) = manifest();
    let found = version_of(&image()).expect("the MCP launcher has a version resource");
    let numeric = version.split('-').next().expect("a version");
    let strings = &found.strings;
    // A version resource holds numbers only, so a pre-release's file version is its release's (0.6.27-alpha -> 0.6.27.0).
    assert_eq!(strings["FileVersion"], format!("{numeric}.0"));
    assert_eq!(strings["ProductVersion"], version);
    assert_eq!(strings["ProductName"], product);
    assert_eq!(strings["CompanyName"], publisher);
    assert!(strings["LegalCopyright"].contains(&publisher));
    assert!(strings["LegalCopyright"].contains("MIT"));
    assert_ne!(strings["FileVersion"], "0.0.0.0");
    assert!(
        !strings["CompanyName"].trim().is_empty(),
        "no publisher is what SmartScreen shows"
    );
}

#[test]
fn the_launcher_describes_itself_as_the_tag_s_did() {
    let found = version_of(&image()).expect("a version resource");
    assert_eq!(
        found.strings["FileDescription"],
        "Codex Auto Resume MCP launcher"
    );
    assert_eq!(
        found.strings["OriginalFilename"],
        "codex-auto-resume-mcp.exe"
    );
}

#[test]
fn the_fixed_part_carries_the_same_numbers_and_the_strings_are_where_windows_looks() {
    let (version, _, _) = manifest();
    let found = version_of(&image()).expect("a version resource");
    let numbers: Vec<u32> = version
        .split('-')
        .next()
        .expect("a version")
        .split('.')
        .map(|part| part.parse().expect("a number"))
        .collect();
    assert_eq!(found.fixed[0], 0xFEEF_04BD, "VS_FIXEDFILEINFO's signature");
    let high = (numbers[0] << 16) | numbers[1];
    let low = numbers[2] << 16;
    assert_eq!(&found.fixed[2..6], &[high, low, high, low]);
    assert_eq!(found.fixed[8..10], [4, 1], "VOS__WINDOWS32, VFT_APP");
    // GetFileVersionInfo's readers look the strings up by the translation's language and code page.
    assert_eq!(found.translation, 0x04b0_0000u32.to_le_bytes());
}

#[test]
fn the_reader_sees_what_it_is_written_to_see() {
    // Every program of this crate carries its own resource since Integration 16 (version_resource.rs): the reader
    // finds the core's with the core's description, not the launcher's; a program with none still reads as none.
    let core = std::fs::read(env!("CARGO_BIN_EXE_codex-auto-resume")).expect("the built core");
    let found = version_of(&core).expect("the core has a version resource");
    assert_eq!(
        found.strings["FileDescription"],
        "Codex Auto Resume (standard edition)"
    );
    assert_eq!(found.strings["OriginalFilename"], "codex-auto-resume.exe");
    assert_eq!(Pe::read(&core).subsystem(), 3);
    let proof =
        std::fs::read(env!("CARGO_BIN_EXE_car-core-proof")).expect("the built proof program");
    assert!(
        version_of(&proof).is_none(),
        "the proof program, never shipped, has none"
    );
    let setup = std::fs::read(env!("CARGO_BIN_EXE_codex-auto-resume-setup"))
        .expect("the built setup program");
    assert_eq!(Pe::read(&setup).subsystem(), 2, "a GUI program reads 2");
}

/// RT_MANIFEST (24) of every program this crate ships: it asks for no elevation (Windows' installer detection would,
/// for a program whose name says setup) and takes a path past 260 characters where Windows allows it, as python.exe's
/// own manifest did (FLOW-7, PLAT-7, PLAT-8).
#[test]
fn every_program_runs_as_the_user_and_takes_a_long_path() {
    for program in [
        env!("CARGO_BIN_EXE_codex-auto-resume"),
        env!("CARGO_BIN_EXE_codex-auto-resume-setup"),
        env!("CARGO_BIN_EXE_codex-auto-resume-mcp"),
        env!("CARGO_BIN_EXE_codex-auto-resume-link"),
    ] {
        let image = std::fs::read(program).unwrap();
        let manifest = Pe::read(&image).resource(24).expect("a manifest");
        let text = std::str::from_utf8(manifest).unwrap();
        assert!(text.starts_with("<?xml version=\"1.0\""), "{program}");
        assert!(text.contains(r#"<requestedExecutionLevel level="asInvoker" uiAccess="false" />"#));
        assert!(text.contains(
            r#"<longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>"#
        ));
        assert!(
            !text.contains('\r'),
            "{program}: the bytes follow the checkout"
        );
    }
}
