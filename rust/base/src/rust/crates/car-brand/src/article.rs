/// Product names and URI schemes in English help and error messages.
pub fn before(name: &str) -> &'static str {
    match name.bytes().next().map(|c| c.to_ascii_lowercase()) {
        Some(b'a' | b'e' | b'i' | b'o' | b'u') => "an",
        _ => "a",
    }
}
