use super::Light;
use std::time::Duration;

impl Light {
    /// Installer motion jobs supply a light clock independent of the bar and
    /// page clock. Only shift the phase of the breath on the drawing's copy.
    pub fn pin_breath(&mut self, now: Duration, elapsed: Duration) {
        self.entered = now.saturating_sub(elapsed);
    }
}
