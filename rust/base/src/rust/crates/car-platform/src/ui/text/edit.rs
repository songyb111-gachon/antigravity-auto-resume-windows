/// Windows ICU boundaries in the original UTF-16, never the joined display copy.
/// If ICU cannot open the iterator, keep the whole input indivisible.
pub fn breaks(text: &[u16], word: bool) -> Vec<usize> {
    use windows::Win32::Globalization::{
        U_ZERO_ERROR, UBRK_CHARACTER, UBRK_WORD, ubrk_close, ubrk_next, ubrk_open,
    };
    if text.is_empty() {
        return vec![0];
    }
    let mut out = vec![0];
    let mut status = U_ZERO_ERROR;
    let kind = if word { UBRK_WORD } else { UBRK_CHARACTER };
    if let Ok(n) = i32::try_from(text.len()) {
        // SAFETY: ICU borrows this slice only until close. Explicit length, root locale.
        unsafe {
            let it = ubrk_open(kind, windows::core::s!(""), text.as_ptr(), n, &mut status);
            if !it.is_null() {
                if status.0 <= 0 {
                    loop {
                        let at = ubrk_next(it);
                        if at <= 0 || at >= n {
                            break;
                        }
                        out.push(at as usize);
                    }
                }
                ubrk_close(it);
            }
        }
    }
    out.push(text.len());
    out
}

/// A single ICU cursor query borrows the field's UTF-16 backing buffer. No
/// allocation proportional to its length, even after deleting a joiner.
pub fn adjacent(text: &[u16], at: usize, on: bool) -> usize {
    use windows::Win32::Globalization::{
        U_ZERO_ERROR, UBRK_CHARACTER, ubrk_close, ubrk_following, ubrk_open, ubrk_preceding,
    };
    let edge = if on { text.len() } else { 0 };
    if at == edge || text.is_empty() {
        return edge;
    }
    let Ok(n) = i32::try_from(text.len()) else {
        return edge;
    };
    let mut status = U_ZERO_ERROR;
    // SAFETY: the iterator cannot outlive the explicitly sized slice.
    unsafe {
        let it = ubrk_open(
            UBRK_CHARACTER,
            windows::core::s!(""),
            text.as_ptr(),
            n,
            &mut status,
        );
        if it.is_null() {
            return edge;
        }
        let at = at.min(text.len()) as i32;
        let pos = if status.0 > 0 {
            -1
        } else if on {
            ubrk_following(it, at)
        } else {
            ubrk_preceding(it, at)
        };
        ubrk_close(it);
        usize::try_from(pos).unwrap_or(edge)
    }
}
impl super::Typesetter {
    /// Independent scale and shelf for input dispatched between paints.
    pub fn for_edit(&self) -> Self {
        let t = Self::new(&self.drawing, &self.locale.to_string_lossy(), self.reading);
        t.set_scale(self.scale());
        t
    }
}
