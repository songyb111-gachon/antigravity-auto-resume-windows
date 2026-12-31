use super::*;
pub fn build(rows: &mut Rows, v: &mut View<'_>, stack: Id, m: &Model) {
    let language = card(v, stack, "field.interface_language");
    rows.field(v, language, m, "interface_language");
    let windows = card(v, stack, "group.windows");
    let startup = group(v, windows, column(0.).pad(Edges::of(3., 0.)));
    check(
        v,
        startup,
        "setting.__startup",
        v.word("field.startup"),
        m.startup,
        false,
        true,
    );
    rows.fields(v, windows, m, "windows");
    let notifications = card(v, stack, "group.notifications");
    for (n, f) in m.fields() {
        if text(f, "group") == Some("notifications") || n == "notices_stay" {
            rows.field(v, notifications, m, n)
        }
    }
}
