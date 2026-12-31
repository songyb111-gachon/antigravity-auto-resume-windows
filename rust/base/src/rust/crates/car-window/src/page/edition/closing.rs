use super::*;

#[test]
fn close_waits_across_save_and_startup_lookup() {
    for (tag, command) in [
        ("save", "update"),
        ("startup.read", "status"),
        ("startup", "startup"),
    ] {
        let (mut b, mut d) = (Book::default(), Data::new());
        b.submit("settings", tag, Call::read(command), Work::Beside, &mut d);
        b.close = true;
        b.flush(&mut d, 0);
        assert!(!b.close && b.stopping(), "{tag}");
        b.reply(b.next, Err(crate::bridge::Error::Lost), &mut d);
        b.flush(&mut d, 0);
        assert!(!b.closes());
    }
}
