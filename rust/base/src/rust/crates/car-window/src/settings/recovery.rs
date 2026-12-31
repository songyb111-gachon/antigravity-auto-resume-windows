use super::*;
pub fn build(rows: &mut Rows, v: &mut View<'_>, stack: Id, m: &Model) {
    let p = card(v, stack, "group.recovery");
    help(v, p, "help.recovery");
    rows.fields(v, p, m, "recovery");
}
