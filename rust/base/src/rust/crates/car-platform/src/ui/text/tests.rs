//! What `ui::text` is held to. Nothing here is on the screen.

use super::super::shown::JOINER;
use super::*;

const BODY: Style = Style {
    size: 12.0,
    weight: Weight::Regular,
};
const KOREAN: &str =
    "지금까지의 작업을 확인하고, 이미 끝난 일은 반복하지 말고 이어서 하라고도 요청합니다.";

fn korean() -> Typesetter {
    Typesetter::new(&Drawing::new().unwrap(), "ko", Reading::LeftToRight)
}

#[test]
fn font_height_rounds_the_design_line_after_scaling_the_em() {
    let setter = Typesetter::new(&Drawing::new().unwrap(), "en", Reading::LeftToRight);
    // Segoe UI regular: 2724 units per line, 2048 per em. At 110 % the 13.2 px em
    // still has an 18 px line, whereas rounding the em up to 14 first would give 19.
    for (scale, pixels) in [(1.0, 16), (1.1, 18), (1.5, 24), (2.0, 32)] {
        setter.set_scale(scale);
        assert_eq!(setter.font_height(BODY).unwrap(), pixels as f32 / scale);
    }
}

#[test]
fn a_korean_line_ends_only_at_a_space() {
    let setter = korean();
    // From the widest word on: a narrower room has to break it.
    let widest = setter
        .paragraph(KOREAN, &Setting::line(BODY))
        .unwrap()
        .narrowest()
        .unwrap();
    let word = setter
        .paragraph("요청합니다.", &Setting::line(BODY))
        .unwrap();
    assert!((widest - word.extent().width).abs() < 0.1, "{widest}");
    for room in widest.ceil() as i32..400 {
        let made = setter
            .paragraph(KOREAN, &Setting::words(BODY, room as f32))
            .unwrap();
        assert!(!made.is_cut(), "{room}");
        for line in made.lines() {
            let rest = made.slice(line.range.end..usize::MAX);
            assert!(
                rest.is_empty() || rest.starts_with(' '),
                "at {room}: a line ends inside a word: {:?} | {rest:?}",
                made.slice(line.range)
            );
        }
    }
}

#[test]
fn a_word_wider_than_its_room_is_broken_and_not_cut() {
    let made = korean()
        .paragraph(
            "반복하지말고이어서하라고도요청합니다",
            &Setting::words(BODY, 50.0),
        )
        .unwrap();
    assert!(made.extent().lines > 2);
    assert!(!made.is_cut());
}

#[test]
fn a_joiner_takes_no_room_and_never_leaves() {
    let setter = korean();
    let line = setter.paragraph(KOREAN, &Setting::line(BODY)).unwrap();
    assert!(line.shown.units().contains(&JOINER));
    let words: f32 = KOREAN
        .split(' ')
        .map(|word| {
            // One syllable has nothing to join: the same letters set with no joiner between them.
            word.chars()
                .map(|c| {
                    setter
                        .paragraph(&c.to_string(), &Setting::line(BODY))
                        .unwrap()
                        .extent()
                        .width
                })
                .sum::<f32>()
        })
        .sum();
    let spaces = KOREAN.matches(' ').count() as f32;
    let space = setter
        .paragraph("가 가", &Setting::line(BODY))
        .unwrap()
        .extent()
        .width
        - 2.0
            * setter
                .paragraph("가", &Setting::line(BODY))
                .unwrap()
                .extent()
                .width;
    assert!((line.extent().width - words - spaces * space).abs() < 0.5);
    for text in [line.text(), line.slice(0..usize::MAX), line.slice(3..19)] {
        assert!(!text.contains('\u{2060}'), "{text:?}");
    }
    assert_eq!(line.text(), KOREAN);
    assert_eq!(line.slice(6..9), "작업을");
}

#[test]
fn an_offset_comes_back_as_it_went_in() {
    let setter = korean();
    let text = "세션 abc-12를 Codex에서 \u{1F600}한글\u{1112}\u{1161}\u{11AB}글 끝";
    let shown = Shown::of(text);
    assert!(
        !String::from_utf16(shown.units())
            .unwrap()
            .contains("\u{1112}\u{2060}")
    );
    let count = text.encode_utf16().count();
    for at in 0..=count {
        assert_eq!(shown.back(shown.forward(at)), at);
        assert_eq!(shown.back(shown.forward_end(at)), at);
    }
    let made = setter.paragraph(text, &Setting::line(BODY)).unwrap();
    let mut at = 0;
    for c in "세션 abc-12를 Codex에서 ".chars() {
        let caret = made.caret(at, false).unwrap();
        let (hit, _) = made
            .hit(Point::new(caret.x + 0.5, caret.y + caret.h / 2.0))
            .unwrap();
        assert_eq!(hit, at, "{c}");
        at += c.len_utf16();
    }
    let boxes = made.boxes(0..2).unwrap();
    assert_eq!(boxes.len(), 1);
    assert!((boxes[0].end_x() - made.caret(2, false).unwrap().x).abs() < 0.01);
}

#[test]
fn a_text_that_holds_a_joiner_of_its_own_keeps_it() {
    let made = korean()
        .paragraph("가\u{2060}나 다라", &Setting::line(BODY))
        .unwrap();
    assert_eq!(made.text(), "가\u{2060}나 다라");
    assert_eq!(made.slice(0..3), "가\u{2060}나");
}

#[test]
fn an_ellipsis_ends_a_line_in_its_room() {
    let setter = Typesetter::new(&Drawing::new().unwrap(), "en", Reading::LeftToRight);
    let setting = |fit, room| Setting {
        fit,
        room,
        ..Setting::line(BODY)
    };
    let text = "A title much longer than the column it stands in";
    let cut = setter
        .paragraph(text, &setting(Fit::Ellipsis, 80.0))
        .unwrap();
    assert!(cut.is_cut() && cut.extent().width <= 80.0);
    assert_eq!(cut.text(), text);
    assert!(
        setter
            .paragraph(text, &setting(Fit::Line, 80.0))
            .unwrap()
            .is_cut()
    );
    assert!(
        !setter
            .paragraph("A", &setting(Fit::Ellipsis, 80.0))
            .unwrap()
            .is_cut()
    );
}

#[test]
fn right_to_left_starts_at_the_right() {
    let drawing = Drawing::new().unwrap();
    let word = "إعدادات";
    let setting = Setting::words(BODY, 200.0);
    let right = Typesetter::new(&drawing, "ar", Reading::RightToLeft);
    let made = right.paragraph(word, &setting).unwrap();
    let boxes = made.boxes(0..word.encode_utf16().count()).unwrap();
    let end = boxes.iter().map(Rect::end_x).fold(0.0, f32::max);
    assert!((end - 200.0).abs() < 0.1, "{boxes:?}");
    assert!(made.caret(0, false).unwrap().x > 150.0);
}

#[test]
fn what_is_kept_is_bounded_and_forgotten() {
    let setter = korean();
    let first = setter.paragraph("하나", &Setting::line(BODY)).unwrap();
    assert!(Rc::ptr_eq(
        &first,
        &setter.paragraph("하나", &Setting::line(BODY)).unwrap()
    ));
    for number in 0..KEPT + 10 {
        setter
            .paragraph(&number.to_string(), &Setting::line(BODY))
            .unwrap();
    }
    assert!(setter.kept() <= KEPT);
    setter.forget();
    assert_eq!(setter.kept(), 0);
}

#[test]
fn the_spaces_a_line_ends_in_can_be_clicked_and_its_break_cannot() {
    let setter = korean();
    let far = |y| Point::new(900.0, y);
    let line = setter.paragraph("abc   ", &Setting::line(BODY)).unwrap();
    assert_eq!(line.lines()[0].range, 0..3);
    assert_eq!(line.lines()[0].end, 6);
    assert_eq!(line.hit(far(5.0)).unwrap(), (6, false));
    let after = line.caret(4, false).unwrap().x;
    assert_eq!(line.hit(Point::new(after + 0.3, 5.0)).unwrap(), (4, false));

    let two = setter.paragraph("ab \r\ncd", &Setting::line(BODY)).unwrap();
    assert_eq!(two.lines()[0].end, 3);
    let below = two.lines()[1].top + 2.0;
    assert_eq!(two.hit(far(5.0)).unwrap(), (3, false), "before the break");
    assert_eq!(two.hit(far(below)).unwrap(), (7, false));

    // The space a line was wrapped at is not seen: past it is the end of the word above.
    let wrapped = setter
        .paragraph("abc def", &Setting::words(BODY, 30.0))
        .unwrap();
    assert_eq!(wrapped.lines().len(), 2);
    assert_eq!(wrapped.lines()[0].end, wrapped.lines()[0].range.end);
    assert_eq!(wrapped.hit(far(5.0)).unwrap(), (3, true));
}

#[test]
fn pictures_use_the_windows_face_of_each_script() {
    for (locale, family) in [
        ("ko", "Malgun Gothic"),
        ("ja", "Yu Gothic UI"),
        ("zh-CN", "Microsoft YaHei UI"),
        ("zh-TW", "Microsoft JhengHei UI"),
        ("th", "Leelawadee UI"),
        ("en", "Segoe UI"),
        ("ar", "Segoe UI"),
        ("vi", "Segoe UI"),
    ] {
        assert_eq!(face_of(locale), family, "{locale}");
    }
}

#[test]
fn korean_command_and_unit_hints_keep_the_original_offsets() {
    let text = "명령 /usage에서 {limit}MB";
    let shown = Shown::of(text);
    assert!(shown.units().contains(&0x200b));
    for at in 0..=text.encode_utf16().count() {
        assert_eq!(shown.back(shown.forward(at)), at);
        assert_eq!(shown.back(shown.forward_end(at)), at);
    }
    let setter = korean();
    let p = setter.paragraph(text, &Setting::words(BODY, 100.)).unwrap();
    assert_eq!(p.text(), text);
    assert_eq!(p.slice(0..usize::MAX), text);
    assert!(
        p.lines()
            .iter()
            .any(|l| p.slice(l.range.clone()).contains("{limit}MB"))
    );
}
