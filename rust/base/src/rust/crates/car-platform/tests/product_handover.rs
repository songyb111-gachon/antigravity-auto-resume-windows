use car_platform::handover::{OPEN_REQUEST_MARK, OPEN_REQUEST_TAKEN};

#[test]
fn product_contract_handover_uses_the_released_identifier_in_both_directions() {
    let expected = match car_brand::names::ID {
        "antigravity" => *b"AARP",
        "codex" => *b"CARP",
        _ => return,
    };
    assert_eq!(OPEN_REQUEST_MARK, u32::from_be_bytes(expected) as usize);
    assert_eq!(OPEN_REQUEST_TAKEN, u32::from_be_bytes(*b"OPEN") as usize);
}
