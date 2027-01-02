//! Check what the mounted card actually offers and says, without calling Windows.
use super::super::tests::reply;
use super::*;
use car_ui::access::{Checked, Ready};

#[test]
fn one_reason_for_three_unavailable_actions_leaves_no_pick_or_arm_request() {
    for locale in ["en", "ko"] {
        for (reason, key) in [
            ("no_power_action", "power.unavailable.no_power_action"),
            ("no_privilege", "power.unavailable.privilege"),
            ("", ""),
        ] {
            let available = reason.is_empty();
            let choices = ["sleep", "hibernate", "shut_down"];
            let actions = choices
                .map(|value| {
                    format!(r#"{{"value":"{value}","available":{available},"reason":"{reason}"}}"#)
                })
                .join(",");
            let mut d = data(0);
            d.complete(
                Read::Power,
                reply(&format!(
                    r#"{{"ok":true,"result":{{"actions":[{actions}]}}}}"#
                )),
                0,
            );
            localized(&d, locale, |s, v, _, _| {
                let id = v.nodes.id(power::SWITCH).unwrap();
                let said = v.tree.get::<power::PowerSwitch>(id).unwrap().said();
                assert_eq!(said.checked, Some(Checked::Off));
                assert_eq!(said.ready == Ready::Yes, available);
                assert_eq!(
                    s.rows.combos[power::FIELDS[0]],
                    if available { choices.to_vec() } else { vec![] }
                );
                for field in power::FIELDS {
                    assert_eq!(
                        v.nodes.stops.contains(&v.nodes.id(field).unwrap()),
                        available
                    );
                }
                assert!(v.nodes.stops.contains(&v.nodes.id("power.logs").unwrap()));
                let mut found = vec![];
                v.tree.walk(|node| {
                    if let Some(widget) = node.widget {
                        let name = widget.said().name.to_string();
                        if name.contains(car_brand::names::ENV_CAR_NO_POWER_ACTION)
                            || name == v.word("power.unavailable.privilege")
                        {
                            found.push(name);
                        }
                    }
                });
                let expected = if available { vec![] } else { vec![v.word(key)] };
                assert_eq!(found, expected);
                let mut out = vec![];
                s.receive(Message::Press(power::SWITCH), &d, &mut out);
                if available {
                    assert!(matches!(out.as_slice(), [Effect::Ask("power.confirm", _)]));
                } else {
                    assert!(out.is_empty());
                }
            })
        }
    }
}
