use super::*;

#[test]
fn second_start_brings_question_forward_and_keeps_last_row() {
    let mut opens = Opens::default();
    let mut raised = 0;
    let mut d = Data::default();
    let b = Book::default();
    let row = format!(
        "message:{}:12345678-1234-1234-1234-123456789abc",
        "a".repeat(64)
    );
    let ask = peer::Request {
        page: Some("pending".into()),
        row: Some(row.clone()),
    };
    assert!(reopen::accepts(&ask, true));
    for request in [peer::Request::read("history"), ask] {
        opens.receive(request, || {
            raised += 1;
            true
        });
        assert!(!opens.take(false, &b, &mut d, 0));
    }
    assert_eq!(raised, 2);
    assert!(opens.blocked(&b, &d));
    assert!(opens.activate(Stance::Minimised, false, &b, &mut d, 0));
    assert!(opens.activate(Stance::Normal, true, &b, &mut d, 1));
    assert_eq!(d.page, "pending");
    assert_eq!(d.queued_row, Some(row));
    d.queued_row = None;
    assert!(!opens.take(true, &b, &mut d, 2));
}

#[test]
fn discard_starts_fresh_at_last_request_only_on_ordinary_close() {
    let mut opens = Opens::default();
    opens.receive(peer::Request::read("pending"), || true);
    opens.receive(peer::Request::read("history"), || true);
    assert!(opens.after_close(false).is_none());
    assert_eq!(
        opens.after_close(true).unwrap().page.as_deref(),
        Some("history")
    );
    assert!(opens.after_close(true).is_none());
    assert!(!opens.blocked(&Book::default(), &Data::default()));
}
