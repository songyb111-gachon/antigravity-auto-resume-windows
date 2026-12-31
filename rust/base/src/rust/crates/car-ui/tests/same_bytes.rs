//! Gate: a picture is the same bytes every time it is drawn, in this process and in another (WINDOW-DESIGN.md 5).

mod common;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::process::CommandExt;
use std::process::Command;

use car_ui::theme::{Appearance, Day, Design, TextSize, Theme};
use common::{SYSTEM, View, picture};

const WORDS: [&str; 12] = [
    "작업이 끊긴 곳에서 이어서 하라고 요청합니다",
    "Settings",
    "세션을 다시 시작합니다. 이미 끝난 일은 반복하지 않습니다.",
    "الإعدادات",
    "日本語の設定を確認しています",
    "Retry now",
    "Waiting for the limit to reset",
    "5시간 한도",
    "Every conversation Codex stopped at its limit goes on by itself",
    "주간 한도",
    "Notifications",
    "알림을 보냅니다",
];

fn views() -> Vec<View> {
    let mut views = Vec::new();
    for design in Design::ALL {
        for appearance in [
            Appearance::Light,
            Appearance::Dark,
            Appearance::Contrast(SYSTEM),
        ] {
            views.push(View {
                language: if design == Design::Classic {
                    "ar"
                } else {
                    "ko"
                },
                theme: Theme::new(appearance, design, Some(Day::Chuseok)),
                text: TextSize::new(1.0),
                scale: if design == Design::Plain { 1.25 } else { 1.5 },
                size: (900, 620),
                scrolled: 37,
            });
        }
    }
    views
}

/// A number the same in every process ([`DefaultHasher::new`] has no seed).
fn number(pixels: &[u8]) -> String {
    let mut hash = DefaultHasher::new();
    pixels.hash(&mut hash);
    format!("{:016x}", hash.finish())
}

const CHILD: &str = "CAR_UI_SAME_BYTES_CHILD";

#[test]
fn two_runs_are_byte_equal() {
    let mut numbers = Vec::new();
    for view in views() {
        let one = picture(&view, &WORDS);
        assert!(
            one == picture(&view, &WORDS),
            "{:?} {:?}: two runs differ",
            view.theme.design(),
            view.theme.appearance()
        );
        numbers.push(number(&one));
    }
    let mut different = numbers.clone();
    different.sort();
    different.dedup();
    assert_eq!(different.len(), numbers.len(), "two looks are one picture");

    if std::env::var_os(CHILD).is_some() {
        println!("numbers {}", numbers.join(" "));
        return;
    }
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "two_runs_are_byte_equal", "--nocapture"])
        .env(CHILD, "1")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&child.stdout);
    let line = said
        .lines()
        .find_map(|line| line.split_once("numbers ").map(|(_, numbers)| numbers))
        .unwrap_or_else(|| panic!("the other process drew nothing: {said}"));
    assert_eq!(line, numbers.join(" "), "another process drew other bytes");
}
