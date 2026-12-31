//! Real HWNDs only under the GUI lock. Never call Show, reveal or SetFocus.
use crate::app::*;
use car_platform::ui::frame::Bounds;
use car_platform::ui::window::modal::Modal;

#[test]
#[ignore = "gui_lock.sh, unshown owner with generated icons"]
fn taskbar_frames_keep_the_small_size_and_drop_restores_the_originals() {
    use car_platform::ui::taskbar::{Button, Icon};
    let icon = |n: u32| Icon::new(n, &vec![255; (n * n * 4) as usize]).unwrap();
    let originals = (icon(32), icon(16));
    let (_mail, w) = owner();
    // A new reader asks the window itself. The animator caches the original sizes.
    let sizes = || {
        let mut reader = Button::new(w.number());
        (reader.size(), reader.small_size())
    };
    {
        let mut button = Button::new(w.number());
        button.originals(&originals);
        assert_eq!(sizes(), (Some(32), Some(16)));
        for key in 1..=32 {
            let side = if key % 2 == 0 { 48 } else { 40 };
            assert!(button.show(key, || Some(icon(side))));
            assert_eq!(sizes(), (Some(side), Some(16)));
            assert!(button.show(key, || panic!("same frame allocated twice")));
        }
    }
    assert_eq!(sizes(), (Some(32), Some(16)));
    assert!(!w.visible());
}

fn owner() -> (Rc<RefCell<Mail>>, Rc<Window>) {
    let mail = Rc::new(RefCell::new(Mail::default()));
    let theme = measure::preferences().theme;
    let plan = Plan {
        kind: Kind::Main,
        title: TITLE,
        at: Pixels::new(-2400, 100, 1000, 618),
        sizes: Sizes::new((1000., 618.), (800., 420.)),
        framed: Some(chrome::framed(&theme)),
    };
    let w = Rc::new(Window::unshown(plan, &mail).unwrap());
    assert!(!w.visible() && !w.foreground());
    (mail, w)
}

#[test]
#[ignore = "gui_lock.sh, hidden owner moved between synthetic work areas"]
fn crossing_reanchors_the_drop_to_the_fields_monitor() {
    let _aware = PerMonitor::enter();
    let (_mail, w) = owner();
    let monitors = Screens(
        [-3000, 0]
            .into_iter()
            .map(|x| screen::Monitor {
                whole: Pixels::new(x, 0, 3000, 1600),
                work: Pixels::new(x, 0, 3000, 1500),
                first: x == 0,
                dpi: Dpi::PLAIN,
            })
            .collect(),
    );
    let room = Room {
        width: 1000,
        height: 618,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    for (x, area) in [(-2400, 0), (300, 1), (-2400, 0)] {
        w.move_to(Pixels::new(x, 100, 1000, 618));
        let (left, top) = ui::popup::origin(&w);
        let field = Pixels::new(left + 60, top + 80, 200, 35);
        let work = monitors.0[area].work;
        assert_eq!(monitors.of(field).unwrap().work, work);
        let popup = floating::place(&monitors, field, room, 12, 17., 220.).unwrap();
        assert!(popup.card.x >= work.x && popup.card.right() <= work.right());
        assert!(popup.card.y >= work.y && popup.card.bottom() <= work.bottom());
        assert!(!w.visible());
    }
}

#[test]
#[ignore = "gui_lock.sh, native system menu of a hidden caption"]
fn caption_commands_have_windows_own_menu_names_without_tracking_a_popup() {
    let (_mail, w) = owner();
    let words = COMMANDS.map(|b| w.word(b).unwrap());
    assert!(words.iter().all(|s| !s.trim().is_empty()));
    assert_eq!(
        words.iter().collect::<std::collections::HashSet<_>>().len(),
        3
    );
    assert!(!w.visible() && !w.foreground());
}

#[test]
#[ignore = "gui_lock.sh, configure IFileSaveDialog without Show"]
fn export_uses_the_first_file_filter_and_leaves_overwrite_to_the_exporter() {
    let (_mail, w) = owner();
    let picker = desktop::Native::File {
        title: String::new(),
        save_as: Some("example.json".into()),
        folder: false,
    };
    let (filesystem, overwrite, folders, filter) = picker.file_options().unwrap();
    assert!(filesystem && !overwrite && !folders);
    assert_eq!(filter, 1);
    assert!(w.enabled() && !w.visible());
}

#[test]
#[ignore = "gui_lock.sh, real modal hold and mouse capture without activation"]
fn releasing_modal_capture_returns_the_owner_enabled_without_stealing_focus() {
    let (mail, w) = owner();
    let theme = measure::preferences().theme;
    let dlg = Modal::new(
        Plan {
            kind: Kind::Dialog {
                owner: &w,
                sizable: false,
                holds: true,
            },
            title: TITLE,
            at: Pixels::new(-2000, 100, 420, 200),
            sizes: Sizes::new((420., 200.), (420., 200.)),
            framed: Some(chrome::framed(&theme)),
        },
        &mail,
        Pixels::new(-3000, 0, 3000, 1500),
        None,
    )
    .unwrap();
    assert!(w.held() && !w.enabled() && dlg.dialog.enabled());
    capture(&dlg.dialog, &mail, true);
    assert!(dlg.dialog.captured() && !w.captured());
    capture(&dlg.dialog, &mail, false);
    assert!(!dlg.dialog.captured() && !dlg.dialog.foreground());
    assert!(
        !mail
            .borrow()
            .0
            .iter()
            .any(|e| matches!(e, Event::Focus(true)))
    );
    drop(dlg);
    assert!(!w.held() && w.enabled() && !w.foreground() && !w.captured());
}
