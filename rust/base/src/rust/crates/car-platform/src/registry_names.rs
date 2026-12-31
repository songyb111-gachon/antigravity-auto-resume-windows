//! A key's value names read back whole (`winreg.EnumValue` until no more): the Rust twins ask how many values the Run
//! key holds, as the tag tests asked their FakeWinreg (seat heldfix). No product code reads it. Kept beside
//! registry.rs, whose length is pinned (I15).

use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::RegEnumValueW;

use crate::registry::{KEY_READ, Open, RegError, Root, WinRegistry, failure};

impl WinRegistry {
    /// The names of every value of the key at `path`, in the order Windows gives them.
    pub fn value_names(&self, root: Root, path: &str) -> Result<Vec<String>, RegError> {
        let key = Open::read(self, root, path, KEY_READ)?;
        let handle = self.handle(key.id);
        let mut names = Vec::new();
        for index in 0u32.. {
            // A value name is at most 16,383 characters.
            let mut name = vec![0u16; 16_384];
            let mut length = u32::try_from(name.len()).unwrap_or(u32::MAX);
            // SAFETY: `name` holds `length` characters; no data or type is asked.
            let code = unsafe {
                RegEnumValueW(
                    handle,
                    index,
                    Some(windows::core::PWSTR(name.as_mut_ptr())),
                    &mut length,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if code == ERROR_NO_MORE_ITEMS {
                break;
            }
            if code != ERROR_SUCCESS {
                return Err(failure(code));
            }
            names.push(String::from_utf16_lossy(&name[..length as usize]));
        }
        Ok(names)
    }
}
