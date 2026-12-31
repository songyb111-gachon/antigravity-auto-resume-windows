use super::*;
use crate::page::{Page, View, Work};

struct Draft;
impl Page for Draft {
    fn build(&mut self, _: &mut View<'_>) {}
    fn receive(&mut self, m: Message, _: &Data, out: &mut Vec<crate::page::Effect>) {
        if matches!(m, Message::Tick) {
            out.push(crate::page::Effect::Call(
                "save",
                crate::bridge::Call::read("update"),
                Work::Action,
            ));
        }
    }
    fn dirty(&self) -> bool {
        true
    }
}

#[test]
fn close_waits_across_update_and_rechecks_failed_save() {
    failed_save(false);
}

#[test]
fn second_pass_failed_save_after_fallback_close_keeps_the_draft() {
    failed_save(true);
}

fn failed_save(fallback: bool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let mut b = Book::default();
    let mut d = Data::new();
    b.page(crate::pages::PageSpec {
        name: "settings",
        tab: "",
        create: || Box::new(Draft),
    });
    b.deliver("settings", Message::Tick, &d);
    let mut watch = Watch {
        event: None,
        signal: Signal::default(),
        leaving: Rc::default(),
    };
    b.flush(&mut d, 0);
    assert!(!watch.answer(true, &root, &mut b, false, String::new, || true));
    assert!(watch.leaving());
    if fallback {
        b.close = true;
        b.flush(&mut d, 0);
        assert!(!watch.answer(true, &root, &mut b, false, String::new, || true));
    }
    let Read::Page(id) = d.drain().pop().unwrap().0 else {
        panic!()
    };
    b.reply(id, Err(crate::bridge::Error::Lost), &mut d);
    b.flush(&mut d, 0);
    assert!(!watch.answer(true, &root, &mut b, false, String::new, || true));
    assert!(!watch.leaving());
}
