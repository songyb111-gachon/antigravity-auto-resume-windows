// The version resource every Rust program of ours carries (Integration 16, seat relsmoke's alpha blocker): made from
// .codex-plugin/plugin.json as v0.6.26's C# programs' were (scripts/build/make_gui.ps1's Get-VersionInfoSource; the tag's
// tests/test_reproducible.py VersionResourceTests) - file version MAJOR.MINOR.PATCH.0, product version the manifest's
// version as written, product the display name, company the publisher, `Copyright (c) <publisher>. MIT License.` and
// the program's own description - written as a .res file (std only: the RES format and VS_VERSIONINFO are fixed
// layouts) that the linker embeds. Without one, Explorer's Properties, SmartScreen and Smart App Control show 0.0.0.0
// with no product or publisher. The text is a pure function of the manifest, so every build stays reproducible.
//
// Not a module: each build script that links one `include!`s this file (car-bin, car-host, car-legacy and the other
// edition's) and calls [`link_version`] once per program. Seat gate2twin wrote it for the MCP launcher in car-bin's build.rs.

include!("cargo_name.rs");

/// The manifest's fields, read once per build script; `manifest` is .codex-plugin/plugin.json.
fn manifest_fields(manifest: &std::path::Path) -> Fields {
    println!("cargo:rerun-if-changed={}", manifest.display());
    let text = std::fs::read_to_string(manifest).unwrap_or_else(|error| {
        panic!(
            "the version resources are made from {}: {error}",
            manifest.display()
        )
    });
    let fields = Fields::from_manifest(&text).unwrap_or_else(|reason| panic!("{reason}"));
    // A shared source manifest supplies the version even for an MCP-only product.
    let names = include!("../car-brand/src/product.in");
    Fields {
        publisher: names.publisher.to_owned(),
        product: names.name.to_owned(),
        ..fields
    }
}

/// What a program is to the linker: `rustc-link-arg-bin=<name>` for an executable, `rustc-link-arg-cdylib` for the DLL.
#[allow(dead_code)] // each build script names one kind or the other
enum Program<'a> {
    Bin(&'a str),
    Dll(&'a str),
}

/// The manifest every executable of ours carries (FLOW-7, PLAT-7, PLAT-8): it runs as the signed-in user and is never
/// raised - Windows' installer detection would ask for administrator rights for a program whose name says setup
/// (BRIDGE.md section 4) - and it takes a path past 260 characters as it is, as python.exe and pythonw.exe did, where
/// Windows allows it at all (LongPathsEnabled; where it does not, the core's own calls name such a path in the extended
/// form, car-machine's winpath::extended). A DLL carries none: Windows reads the setting off the program it is loaded in
/// (src/gui/host.manifest).
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
    </windowsSettings>
  </application>
</assembly>
"#;

/// Writes the program's .res file into OUT_DIR and hands it to the linker for that program alone.
#[allow(dead_code)] // window build scripts use version_info with their own manifest and icon
fn link_version(fields: &Fields, program: Program<'_>, description: &str) {
    let (stem, file_name, dll) = match program {
        Program::Bin(name) => (name, format!("{name}.exe"), false),
        Program::Dll(name) => (name, format!("{name}.dll"), true),
    };
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"))
        .join(format!("{stem}-version.res"));
    std::fs::write(&out, resource(fields, description, &file_name, dll))
        .unwrap_or_else(|error| panic!("{}: {error}", out.display()));
    if dll {
        println!("cargo:rustc-link-arg-cdylib={}", out.display());
    } else {
        let target = cargo_name(stem);
        println!("cargo:rustc-link-arg-bin={target}={}", out.display());
    }
}

struct Fields {
    version: String,
    numbers: [u16; 3],
    publisher: String,
    product: String,
}

impl Fields {
    fn from_manifest(text: &str) -> Result<Fields, String> {
        let manifest: serde_json::Value =
            serde_json::from_str(text).map_err(|error| format!("plugin.json: {error}"))?;
        let field = |pointer: &str| {
            manifest
                .pointer(pointer)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("plugin.json has no text at {pointer}"))
        };
        let version = field("/version")?;
        let numbers = numbers(&version).ok_or_else(|| {
            format!(
                "plugin.json version is not MAJOR.MINOR.PATCH, optionally -alpha or -beta, optionally .2 to .999: {version}"
            )
        })?;
        Ok(Fields {
            version,
            numbers,
            publisher: field("/author/name")?,
            product: field("/interface/displayName")?,
        })
    }
}

/// make_gui.ps1's rule (tests/test_version_rule.py), `^([0-9]+\.[0-9]+\.[0-9]+)(-(alpha|beta)(\.([2-9]|[1-9][0-9]{1,2}))?)?\z`
/// in ASCII digits: the three numbers, each one of a version resource's 16-bit fields.
fn numbers(version: &str) -> Option<[u16; 3]> {
    let (release, rest) = match version.split_once('-') {
        Some((release, rest)) => (release, Some(rest)),
        None => (version, None),
    };
    if let Some(rest) = rest {
        let (word, number) = match rest.split_once('.') {
            Some((word, number)) => (word, Some(number)),
            None => (rest, None),
        };
        if word != "alpha" && word != "beta" {
            return None;
        }
        if let Some(number) = number {
            let bytes = number.as_bytes();
            let digits = !bytes.is_empty() && bytes.iter().all(u8::is_ascii_digit);
            let fine = digits
                && match bytes.len() {
                    1 => (b'2'..=b'9').contains(&bytes[0]),
                    2 | 3 => bytes[0] != b'0',
                    _ => false,
                };
            if !fine {
                return None;
            }
        }
    }
    let parts: Vec<&str> = release.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let mut out = [0u16; 3];
    for (slot, part) in out.iter_mut().zip(&parts) {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *slot = part.parse().ok()?;
    }
    Some(out)
}

enum Value<'a> {
    None,
    Binary(&'a [u8]),
    Text(&'a str),
}

fn utf16z(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn pad(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// One node of a version resource (VS_VERSIONINFO, StringFileInfo, StringTable, String, VarFileInfo, Var): wLength,
/// wValueLength (bytes for binary, UTF-16 units with the terminator for text), wType, the key, padding, the value,
/// and the children, each on a 32-bit boundary. wLength counts no padding after the last byte.
fn node(key: &str, value: Value, children: &[Vec<u8>]) -> Vec<u8> {
    let (kind, value_length, bytes) = match value {
        Value::None => (1u16, 0usize, Vec::new()),
        Value::Binary(data) => (0, data.len(), data.to_vec()),
        Value::Text(text) => {
            let data = utf16z(text);
            (1, data.len() / 2, data)
        }
    };
    let mut out = vec![0u8; 6];
    out.extend(utf16z(key));
    pad(&mut out);
    out.extend(bytes);
    for child in children {
        pad(&mut out);
        out.extend(child);
    }
    let length = u16::try_from(out.len()).expect("a version resource under 64 KiB");
    let value_length = u16::try_from(value_length).expect("a value under 64 KiB");
    out[0..2].copy_from_slice(&length.to_le_bytes());
    out[2..4].copy_from_slice(&value_length.to_le_bytes());
    out[4..6].copy_from_slice(&kind.to_le_bytes());
    out
}

/// The language-neutral Unicode string table the in-box C# compiler writes (block 000004b0, translation 0x0000 0x04b0).
const TABLE: &str = "000004b0";
const TRANSLATION: u32 = 0x04b0 << 16;

fn version_info(fields: &Fields, description: &str, file_name: &str, dll: bool) -> Vec<u8> {
    let [major, minor, patch] = fields.numbers;
    let file_version = format!("{major}.{minor}.{patch}.0");
    let copyright = format!("Copyright (c) {}. MIT License.", fields.publisher);
    let strings: [(&str, &str); 9] = [
        ("Comments", description),
        ("CompanyName", &fields.publisher),
        ("FileDescription", description),
        ("FileVersion", &file_version),
        ("InternalName", file_name),
        ("LegalCopyright", &copyright),
        ("OriginalFilename", file_name),
        ("ProductName", &fields.product),
        ("ProductVersion", &fields.version),
    ];
    let strings: Vec<Vec<u8>> = strings
        .iter()
        .map(|(key, text)| node(key, Value::Text(text), &[]))
        .collect();
    let table = node(TABLE, Value::None, &strings);
    let string_info = node("StringFileInfo", Value::None, &[table]);
    let translation = TRANSLATION.to_le_bytes();
    let var = node("Translation", Value::Binary(&translation), &[]);
    let var_info = node("VarFileInfo", Value::None, &[var]);
    // VS_FIXEDFILEINFO: the signature, structure version 1.0, file and product version, flags mask 0x3f with no flag
    // set, VOS__WINDOWS32, VFT_APP (VFT_DLL for the DLL), no subtype, no date - what the in-box compiler writes for an
    // application (a library).
    let high = (u32::from(major) << 16) | u32::from(minor);
    let low = u32::from(patch) << 16;
    let fixed: Vec<u8> = [
        0xFEEF_04BDu32,
        0x0001_0000,
        high,
        low,
        high,
        low,
        0x3F,
        0,
        0x0000_0004,
        if dll { 0x0000_0002 } else { 0x0000_0001 },
        0,
        0,
        0,
    ]
    .iter()
    .flat_map(|word| word.to_le_bytes())
    .collect();
    node(
        "VS_VERSION_INFO",
        Value::Binary(&fixed),
        &[string_info, var_info],
    )
}

/// One entry of a .res file: its 32-byte header (type and name by number), the data, padding to 32 bits.
fn entry(kind: u16, name: u16, flags: u16, data: &[u8]) -> Vec<u8> {
    let size = u32::try_from(data.len()).expect("a resource under 4 GiB");
    let mut out = Vec::new();
    out.extend(size.to_le_bytes());
    out.extend(32u32.to_le_bytes());
    out.extend(0xFFFFu16.to_le_bytes());
    out.extend(kind.to_le_bytes());
    out.extend(0xFFFFu16.to_le_bytes());
    out.extend(name.to_le_bytes());
    // DataVersion, MemoryFlags, LanguageId (neutral), Version, Characteristics.
    out.extend(0u32.to_le_bytes());
    out.extend(flags.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(data);
    pad(&mut out);
    out
}

/// The .res file: the empty entry every .res file starts with, then RT_VERSION (16) number 1, language neutral,
/// MOVEABLE | PURE (0x30), as rc.exe and the C# compiler write it; in an executable's, RT_MANIFEST (24) number 1 after it.
fn resource(fields: &Fields, description: &str, file_name: &str, dll: bool) -> Vec<u8> {
    let mut out = entry(0, 0, 0, &[]);
    out.extend(entry(
        16,
        1,
        0x30,
        &version_info(fields, description, file_name, dll),
    ));
    if !dll {
        out.extend(entry(24, 1, 0x30, MANIFEST.replace("\r\n", "\n").as_bytes()));
    }
    out
}
