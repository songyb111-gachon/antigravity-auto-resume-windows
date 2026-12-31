//! The parser is private to the verified byte slice. The release writer
//! emits single-disk ZIP32 with local sizes and a central directory.
use crate::{Edition, inflate};
use std::{borrow::Cow, collections::HashSet};

#[derive(Debug, PartialEq, Eq)]
pub struct Bad;
pub(crate) type Result<T> = std::result::Result<T, Bad>;

pub const ADVANCED_PACKAGE: &str = car_brand::names::ADVANCED_PACKAGE;

#[derive(Clone, Copy)]
pub struct Verified<'a>(&'a [u8]);
impl<'a> Verified<'a> {
    pub fn check(data: &'a [u8], length: usize, digest: &str) -> Result<Self> {
        if data.len() > u32::MAX as usize
            || data.len() != length
            || car_platform::paths::sha256_hex(data) != digest
        {
            return Err(Bad);
        }
        Ok(Self(data))
    }

    pub fn archive(&self) -> Result<Archive<'a>> {
        let data = self.0;
        let last = data.len().checked_sub(22).ok_or(Bad)?;
        let end = (last.saturating_sub(65535)..=last)
            .rev()
            .find(|&i| data[i..].starts_with(b"PK\x05\x06") && word(data, i + 20) == Ok(last - i))
            .ok_or(Bad)?;
        let header = &data[end..];
        let count = word(header, 10)?;
        let offset = long(header, 16)?;
        let span = long(header, 12)?;
        if long(header, 4)? != 0
            || word(header, 8)? != count
            || count == 65535
            || offset.checked_add(span) != Some(end)
            || count > span / 46
        {
            return Err(Bad);
        }
        let mut central = &data[offset..end];
        let mut entries = Vec::with_capacity(count);
        let mut ranges = Vec::with_capacity(count);
        let mut names = HashSet::new();
        for _ in 0..count {
            let head = take(&mut central, 46)?;
            let flags = word(head, 8)?;
            let method = word(head, 10)?;
            let crc = long(head, 16)? as u32;
            let compressed = long(head, 20)?;
            let size = long(head, 24)?;
            let start = long(head, 42)?;
            if !head.starts_with(b"PK\x01\x02")
                || head[4] > 63
                || head[6] > 20
                || flags & !0x080e != 0
                || !matches!(method, 0 | 8)
                || word(head, 34)? != 0
                || long(head, 38)? >> 28 == 10
                || size == u32::MAX as usize
            {
                return Err(Bad);
            }
            let raw = take(&mut central, word(head, 28)?)?;
            let name = std::str::from_utf8(raw).map_err(|_| Bad)?;
            take(&mut central, word(head, 30)? + word(head, 32)?)?;
            if !names.insert(name.to_ascii_lowercase()) {
                return Err(Bad);
            }
            let mut local = data.get(start..offset).ok_or(Bad)?;
            let h = take(&mut local, 30)?;
            if !h.starts_with(b"PK\x03\x04")
                || word(h, 4)? != word(head, 6)?
                || word(h, 6)? != flags
                || word(h, 8)? != method
                || take(&mut local, word(h, 26)?)? != raw
            {
                return Err(Bad);
            }
            take(&mut local, word(h, 28)?)?;
            let body = take(&mut local, compressed)?;
            let fields = &head[16..28];
            if flags & 8 != 0 {
                if h[14..26] != [0; 12] && h[14..26] != *fields {
                    return Err(Bad);
                }
                if local.starts_with(b"PK\x07\x08") {
                    take(&mut local, 4)?;
                }
                if take(&mut local, 12)? != fields {
                    return Err(Bad);
                }
            } else if h[14..26] != *fields {
                return Err(Bad);
            }
            if (method == 0 && size != compressed) || (name.ends_with('/') && size != 0) {
                return Err(Bad);
            }
            ranges.push((start, offset - local.len()));
            entries.push(Entry {
                name,
                body,
                size,
                crc,
                method,
            })
        }
        ranges.sort_unstable();
        if !central.is_empty() || ranges.windows(2).any(|p| p[0].1 > p[1].0) {
            return Err(Bad);
        }
        Ok(Archive { entries })
    }
}

fn take<'a>(data: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (v, rest) = data.split_at_checked(n).ok_or(Bad)?;
    *data = rest;
    Ok(v)
}
fn word(data: &[u8], at: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(
        data.get(at..at + 2)
            .ok_or(Bad)?
            .try_into()
            .map_err(|_| Bad)?,
    ) as usize)
}
fn long(data: &[u8], at: usize) -> Result<usize> {
    Ok(u32::from_le_bytes(
        data.get(at..at + 4)
            .ok_or(Bad)?
            .try_into()
            .map_err(|_| Bad)?,
    ) as usize)
}
fn checksum(data: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut n = i as u32;
            let mut j = 0;
            while j < 8 {
                n = (n >> 1) ^ if n & 1 == 1 { 0xedb88320 } else { 0 };
                j += 1;
            }
            t[i] = n;
            i += 1;
        }
        t
    };
    !data.iter().fold(!0u32, |crc, &byte| {
        TABLE[((crc as u8) ^ byte) as usize] ^ (crc >> 8)
    })
}

pub struct Entry<'a> {
    pub name: &'a str,
    body: &'a [u8],
    size: usize,
    crc: u32,
    method: usize,
}
impl Entry<'_> {
    pub fn contents(&self) -> Result<Cow<'_, [u8]>> {
        let output = if self.method == 0 {
            Cow::Borrowed(self.body)
        } else {
            Cow::Owned(inflate::decode(self.body, self.size)?)
        };
        if checksum(&output) != self.crc {
            return Err(Bad);
        }
        Ok(output)
    }
}

pub struct Archive<'a> {
    entries: Vec<Entry<'a>>,
}
impl<'a> Archive<'a> {
    pub fn entries(&self) -> &[Entry<'a>] {
        &self.entries
    }
    pub fn text(&self, name: &str) -> Option<String> {
        let bytes = self
            .entries
            .iter()
            .find(|e| e.name == name)?
            .contents()
            .ok()?;
        Some(
            std::str::from_utf8(&bytes)
                .ok()?
                .trim_start_matches('\u{feff}')
                .to_string(),
        )
    }
    pub fn edition(&self) -> Edition {
        let marker = format!("payload/app/src/{ADVANCED_PACKAGE}/__init__.py");
        if self.entries.iter().any(|e| e.name == marker) {
            Edition::Advanced
        } else {
            Edition::Standard
        }
    }
    pub fn version(&self) -> String {
        crate::version(
            &self
                .text(car_brand::names::PAYLOAD_MANIFEST)
                .unwrap_or_default(),
        )
    }
    pub fn notes(&self, locale: &str) -> Option<String> {
        let own = (locale != "en")
            .then(|| self.text(&format!("payload/app/docs/CHANGELOG.{locale}.md")))
            .flatten();
        crate::notes::section(
            &own.or_else(|| self.text("payload/app/docs/CHANGELOG.md"))?,
            &self.version(),
        )
    }
}

#[cfg(test)]
mod observations {
    use super::*;
    use crate::{contracts::scratch, look, notes};
    use std::fs;

    fn stored<'a>(name: &'a str, body: &'a str) -> Entry<'a> {
        Entry {
            name,
            body: body.as_bytes(),
            size: body.len(),
            crc: checksum(body.as_bytes()),
            method: 0,
        }
    }

    #[test]
    fn the_exact_package_identifies_both_the_install_and_the_download() {
        let temp = scratch("editions");
        for (i, (package, file, edition)) in [
            ("", "", ""),
            ("CODEX_AUTO_RESUME_ADVANCED", "__init__.py", "standard"),
            (ADVANCED_PACKAGE, "other.py", "standard"),
            (ADVANCED_PACKAGE, "__init__.py", "advanced"),
        ]
        .into_iter()
        .enumerate()
        {
            let home = temp.path.join(i.to_string());
            let name = format!("payload/app/src/{package}/{file}");
            let mut entries = vec![];
            if !package.is_empty() {
                let path = home.join("app/src").join(package);
                fs::create_dir_all(&path).unwrap();
                fs::write(path.join(file), "").unwrap();
                entries.push(stored(&name, ""));
            }
            let expected = match edition {
                "advanced" => Some(Edition::Advanced),
                "standard" => Some(Edition::Standard),
                _ => None,
            };
            assert_eq!(
                look::installed(&home, Edition::Advanced, String::new()).installed,
                expected
            );
            assert_eq!(
                Archive { entries }.edition(),
                expected.unwrap_or(Edition::Standard)
            );
        }
    }

    #[test]
    fn both_note_readers_take_one_exact_beta_and_fall_back_to_english() {
        let temp = scratch("notes");
        for (suffix, text) in [("", "English"), (".ko", "한국어")] {
            let name = format!("CHANGELOG{suffix}.md");
            let doc = format!(
                "## v1-beta.20\nwrong\n## v1-beta.2\n- {text}\n- second\n- third\n## v1-beta.1\nolder"
            );
            fs::write(temp.path.join(name), doc).unwrap();
        }
        let en = fs::read_to_string(temp.path.join("CHANGELOG.md")).unwrap();
        let ko = fs::read_to_string(temp.path.join("CHANGELOG.ko.md")).unwrap();
        for version in ["1-beta.2", "1-beta.3"] {
            let json = format!(r#"{{"version":"{version}"}}"#);
            let archive = Archive {
                entries: vec![
                    stored("payload/app/docs/CHANGELOG.md", &en),
                    stored("payload/app/docs/CHANGELOG.ko.md", &ko),
                    stored("payload/app/.codex-plugin/plugin.json", &json),
                ],
            };
            for (language, text) in [("en", "English"), ("ko", "한국어"), ("ar", "English")] {
                let expected = (version == "1-beta.2")
                    .then(|| format!("v1-beta.2\n- {text}\n- second\n- third"));
                assert_eq!(look::notes(&temp.path, language, version), expected);
                assert_eq!(archive.notes(language), expected);
                if let Some(section) = expected {
                    assert_eq!(notes::brief(&section, 2), format!("v1-beta.2\r\n{text}"))
                }
            }
        }
    }
}
