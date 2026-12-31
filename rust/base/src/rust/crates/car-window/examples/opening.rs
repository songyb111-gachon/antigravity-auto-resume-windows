//! Only the GUI-lock runner may run this program.
#![forbid(unsafe_code)]
use car_ui::render_job::Json;
use car_window::bridge::{Answer, Call, Error, Lines, Transport};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

#[derive(Default)]
struct Recorded(Option<Lines>);
impl Transport for Recorded {
    fn open(&mut self, lines: Lines) -> Result<(), Error> {
        self.0 = Some(lines);
        Ok(())
    }
    fn close(&mut self, _: bool) {
        self.0 = None
    }
    fn write(&mut self, line: String) -> Result<(), Error> {
        let j: Json = line.parse().map_err(|_| Error::Unreadable)?;
        macro_rules! golden {
            ($name:literal) => {
                include_str!(concat!(
                    "../../../../../tests/golden/bridge/",
                    $name,
                    ".json"
                ))
            };
        }
        let file: Json = match j["command"].as_str() {
            Some("strings") => golden!("strings"),
            Some("dashboard") => golden!("dashboard"),
            Some("describe") => golden!("describe"),
            Some("settings") => golden!("settings"),
            Some("status") => golden!("status"),
            _ => return Err(Error::Lost),
        }
        .parse()
        .map_err(|_| Error::Unreadable)?;
        let reply = &file["cases"][0]["reply"];
        self.0
            .as_ref()
            .ok_or(Error::Lost)?
            .post(Ok(format!(r#"{{"id":{},"reply":{reply}}}"#, j["id"])));
        Ok(())
    }
    fn once(
        &mut self,
        _: Call,
        _: Duration,
        _: Arc<AtomicBool>,
        done: Box<dyn FnOnce(Answer) + Send>,
    ) {
        done(Err(Error::Lost))
    }
}
fn main() {
    let code = std::panic::catch_unwind(|| {
        if std::env::var("CAR_GUI_LOCKED").as_deref() != Ok("1") || std::env::args_os().len() != 1 {
            return 2;
        }
        car_window::app::measure::opening(Recorded::default()).unwrap_or_else(|err| {
            eprintln!("{err}");
            1
        })
    })
    .unwrap_or(1);
    std::process::exit(code)
}
