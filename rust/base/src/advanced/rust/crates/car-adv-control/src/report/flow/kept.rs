//! The reports a Dashboard keeps ready to send, and what the last check of each named.

use car_machine::json::Value;

use super::{Inner, MAX_BUILDS};

/// The newest reports are kept. What a check named goes with the report it was of: it could not be sent any more, and a
/// Dashboard open for weeks would hold every one there ever was.
pub(super) fn newest(inner: &mut Inner) {
    let Inner {
        builds, checked, ..
    } = inner;
    while builds.len() > MAX_BUILDS {
        builds.remove(0);
    }
    checked.retain(|(sha, _)| builds.iter().any(|build| build.sha256 == *sha));
}

/// The last check of `sha256` named `writes`; nothing is kept for a report that is not.
pub(super) fn checked(inner: &mut Inner, sha256: &str, writes: &[Value]) {
    inner.checked.retain(|(sha, _)| sha != sha256);
    inner.checked.push((sha256.to_owned(), writes.to_vec()));
    newest(inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::flow::Build;

    #[test]
    fn a_check_is_kept_as_long_as_its_report() {
        let mut inner = Inner::default();
        for n in 0..50 {
            let sha256 = n.to_string();
            inner.builds.push(Build {
                raw: String::new(),
                document: Value::Null,
                login: String::new(),
                sha256: sha256.clone(),
            });
            newest(&mut inner);
            checked(&mut inner, &sha256, &[]);
        }
        let kept: Vec<&str> = inner.checked.iter().map(|(sha, _)| sha.as_str()).collect();
        assert_eq!(kept, ["46", "47", "48", "49"]);
    }
}
