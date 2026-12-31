use super::*;
use car_surface::notifier::{Activation, activate};

#[test]
fn a_notifications_cancel_on_a_card_or_in_history_is_announced_once() {
    let _one = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let place = guards("downgrade");
    let host = Knobs::new();
    *host.install_in_progress.lock().unwrap() = Some(Some(true));
    let outside = Recording::new();
    let asked = machine(host, outside.clone(), car_watcher::api::null, &[]);
    let uri = car_surface::notice_uris::cancel_uri(&key().into());
    let speech = car_surface::speech::Speech::new("en", &car_platform::localclock::Crt);
    for sent in [false, true] {
        for card_first in [true, false] {
            let home = converted_with(&place, &format!("receipt-{sent}-{card_first}"), &|store| {
                if sent {
                    let now = 1_788_645_828.;
                    store.set_enabled(true, now).unwrap();
                    assert!(store.reserve(&key(), now, &Default::default()).unwrap());
                    store
                        .update(
                            &key(),
                            &Map::from([
                                ("state".into(), "queued".into()),
                                ("submitted_at".into(), Value::Float(now)),
                            ]),
                            &Default::default(),
                        )
                        .unwrap();
                }
            });
            let home_name = text(&home);
            let control = asked.control(asked.paths(Some(&home_name)).unwrap());
            let buttons = car_watcher::surface::CardButtons(&control);
            let titles = std::cell::RefCell::new(Vec::new());
            let with = Activation {
                control: Some(&buttons),
                announce: Some(&|n| {
                    titles.borrow_mut().push(n.title);
                    Ok(())
                }),
                open_dashboard: None,
                open_link: None,
                open_chat: None,
                log: None,
                stay: Value::Array(vec![]),
            };
            let before = twin_machine::toasts_refused(&place);
            outside.forget();
            for card in [card_first, !card_first] {
                if card {
                    assert_eq!(
                        activate(&speech, &Value::from(uri.as_str()), &with).unwrap(),
                        if card_first {
                            "cancelled"
                        } else {
                            "already_finished"
                        }
                    );
                } else {
                    let (code, out, _) = cli(&asked, &["--home", &home_name, "activate", &uri]);
                    assert_eq!(code, 0, "{out}");
                    if !card_first {
                        assert_eq!(out.contains("cancellation requested"), sent, "{out}");
                    }
                }
            }
            let title = if sent {
                speech.text("event.cancel_requested", &[]).unwrap()
            } else {
                speech.message("toast_cancelled_title").unwrap()
            };
            let expected = if card_first {
                vec![Value::from(title)]
            } else {
                vec![]
            };
            assert_eq!(*titles.borrow(), expected);
            assert_eq!(
                outside.called("announce_request").len(),
                usize::from(sent && !card_first)
            );
            assert_eq!(
                outside.called("announce_cancelled").len(),
                usize::from(!sent && !card_first)
            );
            assert_eq!(
                twin_machine::toasts_refused(&place),
                before + usize::from(!card_first)
            );
            assert_eq!(schema(&home.join("config")), 3);
        }
    }
    twin_machine::nothing_else_reached(&place);
}
