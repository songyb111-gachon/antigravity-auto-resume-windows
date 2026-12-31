//! Windows persists the class in the create operation itself, before the first value.
//! It ignores the supplied class on an existing key.
use super::*;
use windows::Win32::System::Registry::RegQueryInfoKeyW;
use windows::core::PWSTR;

impl<'a> Open<'a> {
    pub(crate) fn tagged(
        registry: &'a dyn Registry,
        path: &str,
        class: &str,
    ) -> Result<Self, RegError> {
        Ok(Self {
            registry,
            id: registry.create_tagged(path, class)?,
        })
    }
}

pub(super) enum Mode<'a> {
    Open,
    Create(Option<&'a str>),
}

impl WinRegistry {
    pub(super) fn access(
        &self,
        root: Root,
        path: &str,
        access: u32,
        mode: Mode<'_>,
    ) -> Result<KeyId, RegError> {
        let class = match mode {
            Mode::Create(Some(value)) => Some(wide(value)),
            _ => None,
        };
        let name = wide(path);
        let mut handle = HKEY::default();
        let root = self.root(root);
        let path = PCWSTR(name.as_ptr());
        let rights = REG_SAM_FLAGS(access);
        let tag = class
            .as_ref()
            .map_or(PCWSTR::null(), |s| PCWSTR(s.as_ptr()));
        // SAFETY: name and any class are NUL-terminated, and both buffers and the
        // output handle live through the call. Only successful opens are kept.
        let code = unsafe {
            match mode {
                Mode::Open => RegOpenKeyExW(root, path, None, rights, &mut handle),
                Mode::Create(_) => RegCreateKeyExW(
                    root,
                    path,
                    None,
                    tag,
                    REG_OPTION_NON_VOLATILE,
                    rights,
                    None,
                    &mut handle,
                    None,
                ),
            }
        };
        if code != ERROR_SUCCESS {
            return Err(failure(code));
        }
        Ok(self.keep(handle))
    }

    pub(super) fn has_class_and_count(
        &self,
        path: &str,
        class: &str,
        expected: u32,
    ) -> Result<bool, RegError> {
        let key = Open::read(self, Root::CurrentUser, path, KEY_READ)?;
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let (mut children, mut values) = (0, 0);
        // SAFETY: key and all output buffers live through the call. len counts UTF-16 units.
        let code = unsafe {
            RegQueryInfoKeyW(
                self.handle(key.id),
                Some(PWSTR(buf.as_mut_ptr())),
                Some(&mut len),
                None,
                Some(&mut children),
                None,
                None,
                Some(&mut values),
                None,
                None,
                None,
                None,
            )
        };
        if code != ERROR_SUCCESS {
            return Err(failure(code));
        }
        Ok(children == 0
            && values == expected
            && buf[..len as usize].iter().copied().eq(class.encode_utf16()))
    }
}
