use super::*;
use crate::ui::{
    Drawing, Pixels, Rect,
    access::{
        Access, Key, Node, Role, Said,
        document::{Content, Part},
        events::Tale,
    },
    text::{Reading, Setting, Style, Typesetter, Weight},
};
#[test]
fn provider_reads_whole_clusters_and_reports_only_movement() {
    let access = Access::new(0, 0, "ko").unwrap();
    let drawing = Drawing::new().unwrap();
    let t = Typesetter::new(&drawing, "ko", Reading::LeftToRight);
    let text = "한😀ab";
    let p = t
        .paragraph(
            text,
            &Setting::words(
                Style {
                    weight: Weight::Regular,
                    size: 12.,
                },
                150.,
            ),
        )
        .unwrap();
    let content = Rc::new(Content::new(p, false));
    let node = |caret| {
        let mut said = Said::new(Role::Edit, "Field");
        said.value = Value::Text(text.into(), Edit::Open);
        said.text = Some(Rc::new(Document {
            parts: vec![Part {
                start: 0,
                top: 0.,
                len: 5,
                content: content.clone(),
            }],
            selection: caret..caret,
            caret,
            origin: Point::default(),
            clip: Rect::new(0., 0., 150., 60.),
            scale: 1.,
        }));
        Node {
            key: Key(1),
            parent: None,
            said,
            at: Pixels::default(),
            shown: Pixels::default(),
            scroll: None,
        }
    };
    access.keep([node(0)], None);
    assert!(access.keep([node(0)], None).is_empty());
    assert_eq!(access.keep([node(3)], None), vec![Tale::Caret(Key(1))]);
    let p = access.shared.provider(Key(1));
    // SAFETY: our providers and ranges, called synchronously in this apartment.
    unsafe {
        let pattern: ITextProvider = p
            .GetPatternProvider(UIA_TextPatternId)
            .unwrap()
            .cast()
            .unwrap();
        let doc = pattern.DocumentRange().unwrap();
        assert_eq!(doc.GetText(-1).unwrap().to_string(), text);
        let other = doc.Clone().unwrap();
        assert!(doc.Compare(&other).unwrap().as_bool());
        doc.ExpandToEnclosingUnit(TextUnit_Character).unwrap();
        assert_eq!(doc.Move(TextUnit_Character, 1).unwrap(), 1);
        assert_eq!(doc.GetText(-1).unwrap().to_string(), "😀");
        assert!(!doc.Compare(&other).unwrap().as_bool());
        assert_eq!(
            doc.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, 1)
                .unwrap(),
            1
        );
        assert_eq!(doc.GetText(-1).unwrap().to_string(), "😀a");
        access.close();
        assert!(doc.GetText(-1).is_err());
    }
}
#[test]
fn a_retained_range_never_returns_a_low_surrogate_or_partial_cluster() {
    let access = Access::new(0, 0, "ko").unwrap();
    let d = Drawing::new().unwrap();
    let t = Typesetter::new(&d, "ko", Reading::LeftToRight);
    let update = |text: &'static str| {
        let p = t
            .paragraph(
                text,
                &Setting::line(Style {
                    weight: Weight::Regular,
                    size: 12.,
                }),
            )
            .unwrap();
        let mut said = Said::new(Role::Edit, "Field");
        said.value = Value::Text(text.into(), Edit::Open);
        said.text = Some(Rc::new(Document {
            parts: vec![Part {
                start: 0,
                top: 0.,
                len: text.encode_utf16().count(),
                content: Rc::new(Content::new(p, false)),
            }],
            selection: 0..0,
            caret: 0,
            origin: Point::default(),
            clip: Rect::new(0., 0., 150., 60.),
            scale: 1.,
        }));
        access.keep(
            [Node {
                key: Key(1),
                parent: None,
                said,
                at: Pixels::default(),
                shown: Pixels::default(),
                scroll: None,
            }],
            None,
        );
    };
    update("abc");
    let mut doc = access.shared.model.borrow().kept[0]
        .node
        .said
        .text
        .as_ref()
        .unwrap()
        .as_ref()
        .clone();
    doc.clip.w = 2.;
    assert_eq!(doc.visible(), vec![std::ops::Range { start: 0, end: 1 }]);
    let p = access.shared.provider(Key(1));
    // SAFETY: only the test's own providers in this apartment.
    unsafe {
        let pattern: ITextProvider = p
            .GetPatternProvider(UIA_TextPatternId)
            .unwrap()
            .cast()
            .unwrap();
        let doc = pattern.DocumentRange().unwrap();
        doc.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, 2)
            .unwrap();
        update("a😀x");
        assert_eq!(&doc.GetText(-1).unwrap()[..], &[0xd83d, 0xde00]);
        assert!(doc.GetText(1).unwrap().is_empty());
        update("ae\u{301}x");
        assert_eq!(doc.GetText(-1).unwrap().to_string(), "e\u{301}");
        assert!(doc.GetText(1).unwrap().is_empty());
    }
}
