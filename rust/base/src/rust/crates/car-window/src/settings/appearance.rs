use super::*;
pub fn build(rows: &mut Rows, v: &mut View<'_>, stack: Id, m: &Model) {
    let p = card(v, stack, "group.appearance");
    rows.fields(v, p, m, "appearance");
}
