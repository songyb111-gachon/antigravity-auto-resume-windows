use super::*;
#[test]
fn a_page_clips_the_lift_only_while_it_overflows() {
    let mut page = Node::new(None, Style::of(Kind::Page), None);
    for (extent, clips) in [(691, false), (692, false), (693, true), (692, false)] {
        page.page.as_mut().unwrap().set_extents(
            Extents {
                viewport: 692,
                extent,
            },
            1.5,
        );
        assert_eq!(page.clips_children(), clips);
    }
}
