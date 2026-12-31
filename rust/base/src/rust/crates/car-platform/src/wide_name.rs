//! `windows::core::w!` takes a literal only, and a name of the product is a row of its table. The same constant text
//! for a row: UTF-16 with its closing zero, made while compiling.

/// The units of `text`. Only ASCII, which is what a window class and the product's own name are.
pub(crate) const fn units<const LENGTH: usize>(text: &str) -> [u16; LENGTH] {
    let bytes = text.as_bytes();
    assert!(
        bytes.len() + 1 == LENGTH && text.is_ascii(),
        "a wide name is ASCII, with one zero after it"
    );
    let mut wide = [0; LENGTH];
    let mut at = 0;
    while at < bytes.len() {
        wide[at] = bytes[at] as u16;
        at += 1;
    }
    wide
}

/// `w!` for a constant expression.
macro_rules! wide_name {
    ($name:expr) => {{
        // Names of the macro's own: an item is not hygienic, and the caller's constant may be called NAME.
        const WIDE_TEXT: &str = $name;
        const WIDE_UNITS: &[u16; WIDE_TEXT.len() + 1] = &$crate::wide_name::units(WIDE_TEXT);
        ::windows::core::PCWSTR::from_raw(WIDE_UNITS.as_ptr())
    }};
}
pub(crate) use wide_name;

#[cfg(test)]
mod tests {
    #[test]
    fn the_same_text_as_a_literal() {
        const NAME: &str = "WindowsForms10.Some Name";
        let (row, literal) = (
            super::wide_name!(NAME),
            windows::core::w!("WindowsForms10.Some Name"),
        );
        // SAFETY: both are constants with a closing zero.
        assert_eq!(unsafe { row.as_wide() }, unsafe { literal.as_wide() });
        assert_eq!(unsafe { *row.as_ptr().add(NAME.len()) }, 0);
    }
}
