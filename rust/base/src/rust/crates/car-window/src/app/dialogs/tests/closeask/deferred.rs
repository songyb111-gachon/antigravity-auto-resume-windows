use super::*;

#[test]
fn disarm_then_close_then_edit() {
    for edited in [false, true] {
        for ok in [false, true] {
            let mut p = Pump::draft("settings");
            p.press("undo");
            p.press("disarm");
            p.close();
            assert!(p.book.stopping() && !p.book.close && !p.host.drawing());
            if edited {
                p.press("edit");
            }
            let Read::Page(id) = p.data.drain().pop().unwrap().0 else {
                panic!()
            };
            let answer = if ok {
                Ok(car_surface::wire::Reply::Ok(Default::default()))
            } else {
                Err(crate::bridge::Error::Lost)
            };
            p.book.reply(id, answer, &mut p.data);
            p.turn();
            assert_eq!(p.book.closes(), ok && !edited);
            assert_eq!(p.host.drawing(), ok && edited);
        }
    }
}

#[test]
fn disarm_and_message_wait_for_each_other_and_composition() {
    for first in [0, 1] {
        let mut p = Pump::draft("settings");
        p.press("undo");
        p.press("disarm");
        p.close();
        p.book.page(PageSpec {
            name: "pending",
            tab: "",
            create: || Box::new(Draft(true)),
        });
        p.book.deliver("pending", Message::Press("write"), &p.data);
        p.turn();
        let ids = p
            .data
            .drain()
            .into_iter()
            .map(|(r, _)| match r {
                Read::Page(id) => id,
                _ => panic!(),
            })
            .collect::<Vec<_>>();
        assert_eq!(ids.len(), 2);
        for j in [first, 1 - first] {
            p.book.reply(
                ids[j],
                Ok(car_surface::wire::Reply::Ok(Default::default())),
                &mut p.data,
            );
            if j == 1 {
                p.book.deliver("pending", Message::Press("edit"), &p.data);
            }
            if j != first {
                p.book.composing = true;
            }
            p.turn();
            assert!(!p.book.close && !p.host.drawing());
        }
        p.press("edit");
        p.book.composing = false;
        p.turn();
        assert_eq!(p.host.exit, Exit::Ready);
        assert_eq!(p.book.unsaved(&p.data).unwrap().0, "pending");
        p.host.exit = Exit::Asking("pending");
        p.host.answered(
            ResultOf::Dialog(Outcome::Accept, None),
            &mut p.book,
            &p.data,
        );
        p.turn();
        assert_eq!(p.host.exit, Exit::Ready);
        assert!(!p.book.closes());
    }
}
#[test]
fn retry_with_open_while_minimised() {
    let mut p = Pump::draft("settings");
    let mut opens = Opens::default();
    p.close();
    p.host.exit = Exit::Asking("settings");
    p.host.answered(ResultOf::Unavailable, &mut p.book, &p.data);
    p.close();
    assert_eq!(p.host.exit, Exit::Ready);
    p.host.exit = Exit::Asking("settings");
    opens.receive(car_platform::ui::peer::Request::read("history"), || {
        p.host.reviewing()
    });
    assert!(opens.activate(Stance::Minimised, false, &p.book, &mut p.data, 0));
    p.host.answered(
        ResultOf::Dialog(Outcome::Cancel, None),
        &mut p.book,
        &p.data,
    );
    p.turn();
    assert!(opens.activate(Stance::Normal, true, &p.book, &mut p.data, 1));
    assert_eq!(p.data.page, "history");
    assert!(!p.host.drawing() && !p.book.closes() && p.book.dirty());
}

#[test]
fn message_reverted_while_saving_still_waits_for_its_new_base() {
    let mut p = Pump::draft("pending");
    p.book.deliver("pending", Message::Press("write"), &p.data);
    p.turn();
    p.book.deliver("pending", Message::Press("undo"), &p.data);
    p.close();
    assert!(!p.book.closes() && !p.host.drawing());
    let Read::Page(id) = p.data.drain().pop().unwrap().0 else {
        panic!()
    };
    p.book.reply(
        id,
        Ok(car_surface::wire::Reply::Ok(Default::default())),
        &mut p.data,
    );
    p.book.deliver("pending", Message::Press("edit"), &p.data);
    p.turn();
    assert_eq!(p.host.exit, Exit::Ready);
}
