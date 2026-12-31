//! A program that answers the picture generators' two jobs with this crate's own pages (`car_ui::render_job`), and lays two
//! pictures over each other (`car_ui::audit::compare`). It opens no window, and it is no part of the product.
//!
//! * no argument, or `--probe` and the job's name as the host is given it, with the job in the environment: answers it, as
//!   the C# programs do.
//! * `compare <picture> <picture> [--pass <0 to 255>]`: two PNG files, or the folders of two window jobs, frame by
//!   frame. Ends with 0 when they are the same, 1 when they differ and 2 when one cannot be read.
//!
//! Anything else is refused.

mod pages;

use std::path::Path;

use car_platform::ui::Drawing;
use car_platform::ui::png::Picture;
use car_ui::audit::compare::compare;
use car_ui::render_job::{Asked, asked, host, window};

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let code = match arguments[..] {
        [] | ["--probe", _] => job(),
        ["compare", one, other] => compared(one, other, 0),
        ["compare", one, other, "--pass", pass] => pass
            .parse()
            .map_or_else(|_| refused(), |pass| compared(one, other, pass)),
        _ => refused(),
    };
    std::process::exit(code);
}

fn refused() -> i32 {
    eprintln!(
        "window_jobs: a job in the environment, or compare <picture> <picture> [--pass <0 to 255>]"
    );
    2
}

fn job() -> i32 {
    match asked(|name| std::env::var(name).ok()) {
        None => refused(),
        Some(Asked::Window { job }) => window::run(&job, &mut pages::Pages::default()),
        Some(Asked::Host { job, answer }) => match host::Drawn::new(pages::Small::default()) {
            Ok(mut small) => {
                let (input, output) = (std::io::stdin().lock(), std::io::stdout().lock());
                host::run(&job, &answer, &mut small, input, output)
            }
            Err(error) => {
                eprintln!("{error}");
                2
            }
        },
    }
}

type Read = Result<Vec<(u64, Picture)>, String>;

fn read(from: &str) -> Read {
    let path = Path::new(from);
    if path.is_dir() {
        return window::read_frames(path);
    }
    let drawing = Drawing::new().map_err(|error| error.to_string())?;
    let picture = drawing.read_png(path).map_err(|error| error.to_string())?;
    Ok(vec![(0, picture)])
}

fn compared(one: &str, other: &str, pass: u8) -> i32 {
    let (one, other) = match (read(one), read(other)) {
        (Ok(one), Ok(other)) => (one, other),
        (Err(error), _) | (_, Err(error)) => {
            eprintln!("{error}");
            return 2;
        }
    };
    let indexes = |all: &[(u64, Picture)]| all.iter().map(|each| each.0).collect::<Vec<_>>();
    if indexes(&one) != indexes(&other) {
        eprintln!(
            "the two jobs have other frames: {} and {}",
            one.len(),
            other.len()
        );
        return 2;
    }
    let mut same = true;
    for ((index, one), (_, other)) in one.iter().zip(&other) {
        match compare(one, other, pass) {
            Ok(found) => {
                same &= found.is_same();
                print!("picture {index}: {found}");
            }
            Err(error) => {
                eprintln!("picture {index}: {error}");
                return 2;
            }
        }
    }
    i32::from(!same)
}
