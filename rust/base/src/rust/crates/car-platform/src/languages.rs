//! `l10n._windows_preferred()` (v0.6.26): the Windows user's preferred UI languages, most preferred first - the
//! `GetUserPreferredUILanguages(MUI_LANGUAGE_NAME)` list Electron's `app.getPreferredSystemLanguages()` reads, which is
//! how the ChatGPT app picks its own language. Where the language setting is `system`, car-words' `from_system` takes
//! the first of these (`preferred_languages`: after CODEX_AUTO_RESUME_LANG, before LC_ALL / LC_MESSAGES / LANG).
//!
//! The reference asks twice: once with no buffer for the size, then with a buffer of that many characters; either
//! call failing, or anything raising, is the empty list ("an unavailable probe means English, never a guess"). The
//! answer is the buffer's first `size` characters (the size the second call wrote back, never past the buffer), split
//! at every NUL, the empty pieces dropped. [`preferred_from`] is that algorithm over a stand-in for the call (the
//! diffs hand it lists, never this PC's); [`preferred_ui_languages`] asks Windows.

use windows::Win32::Globalization::GetUserPreferredUILanguages;
use windows::core::PWSTR;

/// `MUI_LANGUAGE_NAME`: the languages as names (`ko-KR`), not as LANGIDs.
pub const MUI_LANGUAGE_NAME: u32 = 0x8;

/// One `GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &count, buffer, &size)` call: `None` is the size question
/// (a NULL buffer); `size` is the call's in/out character count; the answer is whether the call succeeded.
pub type Ask<'a> = &'a dyn Fn(Option<&mut [u16]>, &mut u32) -> bool;

/// The reference's two calls and its reading of the buffer, over `ask`.
pub fn preferred_from(ask: Ask) -> Vec<String> {
    let mut size = 0u32;
    if !ask(None, &mut size) {
        return Vec::new();
    }
    // `ctypes.create_unicode_buffer(size)`; a size no memory can hold raises (MemoryError), which is the empty list.
    let mut buffer: Vec<u16> = Vec::new();
    if buffer.try_reserve_exact(size as usize).is_err() {
        return Vec::new();
    }
    buffer.resize(size as usize, 0);
    if !ask(Some(&mut buffer), &mut size) {
        return Vec::new();
    }
    let end = (size as usize).min(buffer.len());
    split(&buffer[..end])
}

/// `[tag for tag in text.split("\x00") if tag]`. A lone surrogate is read as U+FFFD: the only reader of a tag is
/// `l10n.normalize`, which answers the same for both (a language subtag with one is no catalog's; a later subtag
/// with one names no script or region a catalog is chosen by).
fn split(units: &[u16]) -> Vec<String> {
    units
        .split(|unit| *unit == 0)
        .filter(|piece| !piece.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// The real call.
fn windows_ask(buffer: Option<&mut [u16]>, size: &mut u32) -> bool {
    let mut count = 0u32;
    let pointer = buffer.map(|units| PWSTR(units.as_mut_ptr()));
    // SAFETY: `count` and `size` are ours; where a buffer is given, `size` is its length in characters (the size
    // question's answer, the buffer made that long), so Windows writes inside it.
    unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, pointer, size) }.is_ok()
}

/// `l10n._windows_preferred()`: this user's preferred UI languages, most preferred first; empty where Windows gives
/// none.
pub fn preferred_ui_languages() -> Vec<String> {
    preferred_from(&windows_ask)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn the_two_calls_and_the_split() {
        let content = wide("ko-KR\0en-US\0\0");
        let calls = Cell::new(0);
        let ask = |buffer: Option<&mut [u16]>, size: &mut u32| {
            calls.set(calls.get() + 1);
            match buffer {
                None => *size = content.len() as u32,
                Some(buffer) => buffer[..content.len()].copy_from_slice(&content),
            }
            true
        };
        assert_eq!(preferred_from(&ask), ["ko-KR", "en-US"]);
        assert_eq!(calls.get(), 2);
        assert!(preferred_from(&|_: Option<&mut [u16]>, _: &mut u32| false).is_empty());
        // The second call failing is the empty list too.
        let second_fails = |buffer: Option<&mut [u16]>, size: &mut u32| {
            *size = 4;
            buffer.is_none()
        };
        assert!(preferred_from(&second_fails).is_empty());
    }

    #[test]
    fn windows_answers_a_list_of_names() {
        // Whatever this account's languages are, each is a name with no NUL in it (read only; nothing is changed).
        for tag in preferred_ui_languages() {
            assert!(!tag.is_empty() && !tag.contains('\0'), "{tag:?}");
        }
    }
}
