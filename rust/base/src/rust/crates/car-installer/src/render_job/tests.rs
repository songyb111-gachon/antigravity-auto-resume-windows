#[path = "plans.rs"]
mod plans;
use super::*;

#[test]
fn the_picture_clock_visits_the_real_pages_and_waits_for_the_bar() {
    let job = r#"{
        "edition":"standard", "locale":"en", "version":"0.6.29-beta.3",
        "flow":"update","from":"0.6.28","targets":["button.forward"],
        "events":[{"unpacked":1.0},{"line":"  Copying the program files into place"},
                  {"line":"progress: files 1/2"}]
    }"#
    .parse::<Json>()
    .unwrap();
    let drawing = Drawing::new().unwrap();
    let t = typesetter(&drawing, "en", Direction::LeftToRight);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let layout = Layout {
        measure: Measuring {
            measure: &t,
            text: TextSize::default(),
            scale: 1.5,
        },
        flow: Direction::LeftToRight,
        theme: &theme,
        work_height: 0,
        commands: Default::default(),
    };
    let mut driver = Driver::new(&job);
    let mut notes = vec![];
    let mut put = |json: &str| driver.put(&json.parse::<Json>().unwrap(), &layout, &mut notes);
    let start = put(r#"{"page":"welcome","hover":"button.forward","moment":0}"#).unwrap();
    assert_eq!((start.room.width, start.room.height), (900, 900));
    assert!(start.node(Action::Forward).is_some());
    let options = put(r#"{"page":"options","pressed":"button.forward","moment":200}"#).unwrap();
    assert_eq!(options.page, Page::Options);
    assert!(options.node(Action::SignIn).is_none());
    assert_eq!(
        put(r#"{"page":"welcome"}"#).err().as_deref(),
        Some("the window is on options and cannot go back to welcome")
    );
    assert!(put(r#"{"page":"progress","progress":4}"#).is_err());
    let working = put(r#"{"page":"progress","progress":1,"log":false,"moment":500}"#).unwrap();
    assert!(working.node(Action::Log).is_none());
    assert!(put(r#"{"page":"finish","progress":2,"moment":520}"#).is_err());
    assert!(put(r#"{"page":"progress","progress":0}"#).is_err());
    let still_over = put(r#"{"page":"progress","hover":"button.forward","moment":600}"#).unwrap();
    assert!(still_over.node(Action::Forward).is_none());
    let heard = put(r#"{"page":"progress","log":true,"progress":3,"moment":1000}"#).unwrap();
    assert!(heard.node(Action::Log).is_some());
    let filling = put(r#"{"page":"finish","moment":1500}"#).unwrap();
    assert_eq!(filling.page, Page::Progress);
    assert!(filling.node(Action::Forward).is_none());
    let end = put(r#"{"page":"finish","moment":2000}"#).unwrap();
    assert_eq!(end.page, Page::Finish);
    assert!(notes.is_empty());
    assert!(driver.window.flow.updates_installed());
    assert_eq!(driver.window.bar.shown(&driver.clock), 1.);
    assert_eq!(
        driver.window.log,
        "  Copying the program files into place\r\nExit code: 0\r\n"
    );
}

fn folder() -> crate::folder::Folder {
    crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-render-job-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap()
}

fn render(dir: &Path, mut job: Json, code: i32) -> Json {
    job["out"] = dir.to_str().unwrap().into();
    let path = dir.join("job.json");
    fs::write(&path, job.to_string()).unwrap();
    let result = run(&path);
    let report = fs::read_to_string(dir.join("frames.json"))
        .unwrap()
        .parse::<Json>()
        .unwrap();
    assert_eq!(result, code, "{report}");
    report
}

#[test]
fn setup_requires_a_scale() {
    let dir = folder();
    let job: Json = r#"{"theme":"light","frames":[]}"#.parse().unwrap();
    assert_eq!(render(&dir.path, job, 2)["error"], "missing scale");
}

#[test]
fn setup_never_asks_windows_for_its_theme() {
    let dir = folder();
    let mut job: Json = r#"{"scale":1.5,"frames":[]}"#.parse().unwrap();
    for theme in ["contrast", "system"] {
        job["theme"] = theme.into();
        assert_eq!(render(&dir.path, job.clone(), 2)["error"], "unknown theme");
    }
}

#[test]
fn setup_cuts_the_still_from_the_client() {
    let dir = folder();
    let d = Drawing::new().unwrap();
    let job: Json = r#"{"scale":1.5,"theme":"light","locale":"en","version":"0.6.29",
        "still":{"corner":"squircle","dpi":144},"frames":[{"index":0,"page":"welcome"}]}"#
        .parse()
        .unwrap();
    let report = render(&dir.path, job.clone(), 0);
    assert_eq!(report["client"], Json::from([900, 900]));
    let png = d.read_png(&dir.path.join("still-00000.png")).unwrap();
    assert_eq!((png.width, png.height), (900, 900));
    for (x, y) in [(0, 0), (899, 0), (899, 899), (0, 899)] {
        assert_eq!(png.pixel(x, y)[3], 0);
    }
    assert_eq!(png.pixel(450, 450)[3], 255);

    // Cut the unframed RGB client with the window's own code.
    let raw = fs::read(dir.path.join("00000.rgb")).unwrap();
    let mut expected = Picture {
        width: 900,
        height: 900,
        bytes: raw
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0], 255])
            .collect(),
    };
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    assert!(chrome::cut(&mut expected, &theme, Corner::Own, 144));
    assert!(png.bytes == expected.bytes);
}

#[test]
fn still_and_edge_apply_the_dashboard_mask_at_both_dpis() {
    let drawing = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    for dpi in [96u32, 144] {
        let dir = folder();
        let mut job:Json=r#"{"theme":"light","locale":"en","still":{"corner":"squircle"},"frames":[{"index":0,"page":"welcome"}]}"#.parse().unwrap();
        job["scale"] = (f64::from(dpi) / 96.).into();
        job["still"]["dpi"] = dpi.into();
        let mut writer = Writer::default();
        writer.draw(&job, &dir.path).unwrap();
        let mut expected = writer.before.unwrap();
        assert!(chrome::cut(&mut expected, &theme, Corner::Own, dpi));
        let still = drawing.read_png(&dir.path.join("still-00000.png")).unwrap();
        assert!(still.bytes == expected.bytes);
        let stills = job.clone();
        let mut stills = std::iter::once(expected.bytes).chain(std::iter::from_fn(|| {
            let mut writer = Writer::default();
            writer.draw(&stills, &dir.path).unwrap();
            let mut again = writer.before.unwrap();
            chrome::cut(&mut again, &theme, Corner::Own, dpi).then_some(again.bytes)
        }));
        job["still"] = Json::Null;
        job["edge_dpi"] = dpi.into();
        // Drawn anew, so not always to the byte while another program draws the same face (the last test here tells why).
        let (mut edges, mut expected) = (vec![], vec![]);
        let same = (0..12).any(|_| {
            expected.push(stills.next().unwrap());
            let mut edge = Writer::default();
            edge.draw(&job, &dir.path).unwrap();
            edges.push(edge.before.unwrap().bytes);
            edges.iter().any(|edge| expected.contains(edge))
        });
        assert!(same, "no edge of twelve is the still's, at {dpi} dpi");
    }
}
#[test]
fn a_pinned_job_sets_the_script_face_and_default_text_at_the_given_scale() {
    let d = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let writer = Writer {
        scale: 1.5,
        ..Default::default()
    };
    for (locale, face) in [("en", "Segoe UI"), ("ko", "Malgun Gothic")] {
        let t = typesetter(&d, locale, Direction::LeftToRight);
        assert_eq!(t.face(), face);
        let layout = writer.layout(&t, Direction::LeftToRight, &theme);
        assert_eq!(layout.measure.text, TextSize::default());
        assert_eq!(layout.measure.scale, 1.5);
    }
    let dir = folder();
    let mut job: Json =
        r#"{"scale":1.5,"theme":"light","locale":"en","frames":[{"index":0,"page":"welcome"}]}"#
            .parse()
            .unwrap();
    // While another program draws the same face, DirectWrite answers the edge of one letter (the A of "Auto") in one of two
    // ways, whatever process asks: a quarter to a half of the runs here, never on a quiet PC. So a picture with a text
    // size must be, to the byte, one that is drawn without; both are drawn again, for either may be the odd one.
    let drawn = |job: &Json| {
        render(&dir.path, job.clone(), 0);
        fs::read(dir.path.join("00000.rgb")).unwrap()
    };
    let plain = job.clone();
    job["text"] = 2.25.into();
    let odd = |one: &[u8], other: &[u8]| {
        assert_eq!(one.len(), other.len());
        one.iter().zip(other).filter(|(a, b)| a != b).count()
    };
    let (mut sized, mut without): (Vec<Vec<u8>>, Vec<Vec<u8>>) = Default::default();
    let mut least = usize::MAX;
    for _ in 0..24 {
        let one = drawn(&job);
        least = without
            .iter()
            .map(|other| odd(&one, other))
            .fold(least, usize::min);
        sized.push(one);
        let one = drawn(&plain);
        least = sized
            .iter()
            .map(|other| odd(&one, other))
            .fold(least, usize::min);
        without.push(one);
        if least == 0 {
            break;
        }
    }
    assert_eq!(least, 0, "bytes that differ from every picture without it");
}
