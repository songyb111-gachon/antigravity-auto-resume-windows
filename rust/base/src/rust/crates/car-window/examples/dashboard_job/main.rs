//! Offscreen jobs only. This example never enters app::run or creates an HWND.
#![forbid(unsafe_code)]
mod canned;
include!("driver.rs");
fn main() {
    run(|_, _, _| Box::new(NoPlug))
}

#[cfg(test)]
mod motion;
#[cfg(test)]
mod tests;
