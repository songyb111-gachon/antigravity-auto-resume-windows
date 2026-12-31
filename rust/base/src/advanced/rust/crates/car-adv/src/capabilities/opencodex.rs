//! The code of `open_codex_button`: `control::opencodex`'s button, an action core never asks anything.

use car_config::Paths;

use super::Code;
use crate::control::opencodex::OpenCodexButton;

impl Code for OpenCodexButton {
    fn as_any(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }
}

/// `make(paths)`.
pub fn make(paths: &Paths) -> Option<Box<dyn Code>> {
    Some(Box::new(OpenCodexButton::new(paths, None, None)))
}
