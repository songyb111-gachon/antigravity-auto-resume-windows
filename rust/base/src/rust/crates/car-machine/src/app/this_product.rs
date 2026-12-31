//! Which of the four products this build is, read from its table of names (`car-brand/src/codex.rs`, or the file a
//! sister names). A made-up name may use a real product's id; a real product's name may not stand beside another's id.

use super::ids::ProductId;

pub(super) const SLUG: &str = include!("../../../car-brand/src/product.in").slug;
pub(super) const MARKER: &str = include!("../../../car-brand/src/product.in").marker;

pub(super) const THIS: ProductId = by_id(include!("../../../car-brand/src/product.in").id);

const fn by_id(id: &str) -> ProductId {
    match id.as_bytes() {
        b"codex" => ProductId::Codex,
        b"antigravity" => ProductId::Antigravity,
        b"grok" => ProductId::Grok,
        b"claude" => ProductId::Claude,
        _ => panic!("the table of names has an id of no product"),
    }
}

const fn same(one: &str, other: &str) -> bool {
    let (one, other) = (one.as_bytes(), other.as_bytes());
    if one.len() != other.len() {
        return false;
    }
    let mut at = 0;
    while at < one.len() {
        if one[at] != other[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// Whether a build may carry this id beside this slug.
const fn agree(this: ProductId, slug: &str) -> bool {
    let mut at = 0;
    while at < ProductId::ALL.len() {
        let each = ProductId::ALL[at];
        if same(slug, each.known_slug()) && this as u8 != each as u8 {
            return false;
        }
        at += 1;
    }
    true
}

const _: () = assert!(
    agree(THIS, SLUG),
    "the table of names has one product's id and another product's name"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_never_stands_beside_another_products_name() {
        for one in ProductId::ALL {
            for other in ProductId::ALL {
                assert_eq!(agree(one, other.known_slug()), one == other);
            }
            assert!(agree(one, "example-auto-resume"));
        }
        assert!(agree(THIS, SLUG));
        assert!(!same("a", "b") && !same("a", "aa") && same("ab", "ab"));
    }

    #[test]
    fn every_id_is_its_own_product() {
        let ids = ["codex", "grok", "antigravity", "claude"];
        assert_eq!(ids.map(by_id), ProductId::ALL);
    }

    #[test]
    #[should_panic(expected = "an id of no product")]
    fn an_unknown_id_is_refused() {
        by_id("codex ");
    }
}
