use super::*;

#[test]
fn product_contract_desktop_state() {
    let mut data = Data::new();
    let json = FULL.replace(
        r#""enabled":true"#,
        r#""enabled":true,"desktop":{"relay":"waiting_for_app"}"#,
    );
    data.complete(Read::Dashboard, reply(&json), 0);
    let state = Model::read("en", &data);
    assert_eq!(state.now[2], "waiting_for_app");
}
