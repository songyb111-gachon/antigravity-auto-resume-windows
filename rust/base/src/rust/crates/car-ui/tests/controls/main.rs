//! The gate of the controls (WINDOW-DESIGN.md, step W1b): every state of each in every design, theme, scale and letter
//! size, read either way, is one picture and always the same one; it is the C# window's; and nothing but the light asks
//! the clock for another frame while nothing happens.

mod behaviour;
#[path = "../common/mod.rs"]
mod common;
mod reference;
mod stage;
mod states;

use car_ui::theme::{Appearance, Design, TextSize, Theme};
use stage::{Kit, View, cases, draw};

/// Writes what is drawn into the folder CAR_CONTROLS_OUT names, for a person or a program to lay beside the C#
/// window's: `<design>-<theme>-<scale>-<case>.raw`, its width and height (i32) and its pixels (BGRA).
#[test]
#[ignore = "writes pictures to a folder: only to look at"]
fn write_the_pictures() {
    let folder = std::env::var_os("CAR_CONTROLS_OUT").expect("CAR_CONTROLS_OUT names the folder");
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    let mut index = String::new();
    let kit = Kit::new();
    let setter = kit.setter("en");
    for design in Design::ALL {
        for (appearance, name) in [
            (Appearance::Light, "light"),
            (Appearance::Dark, "dark"),
            (Appearance::Contrast(reference::PLAIN), "contrast"),
        ] {
            for scale in [1.0, 1.5, 2.0, 2.25] {
                let view = View {
                    theme: Theme::new(appearance, design, None),
                    scale,
                    text: TextSize::new(1.0),
                    language: "en",
                };
                let skin = kit.skin(&view);
                for (case, mut scene) in cases(&view, &setter) {
                    let picture = draw(&kit, &view, &setter, &skin, &mut scene);
                    let design = design.name();
                    let name = format!("{design}-{name}-{}-{case}", scale * 100.0);
                    let mut bytes = (picture.width as i32).to_le_bytes().to_vec();
                    bytes.extend((picture.height() as i32).to_le_bytes());
                    bytes.extend(&picture.pixels);
                    std::fs::write(folder.join(format!("{name}.raw")), bytes).unwrap();
                    let at = picture.control;
                    index += &format!("{name}\t{}\t{}\t{}\t{}\n", at.x, at.y, at.w, at.h);
                }
            }
        }
    }
    std::fs::write(folder.join("index.txt"), index).unwrap();
}
