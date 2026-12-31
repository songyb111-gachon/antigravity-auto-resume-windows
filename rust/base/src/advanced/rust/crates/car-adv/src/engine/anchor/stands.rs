//! Whether what brought an occasion still stands, right before a request is made for it.

use super::*;

impl WindowAnchor {
    /// Whether a person still has what brought an occasion: its time still picked, or Start right after a reset still
    /// on. Asked before the second reading and again right before a request, twenty seconds and a usage read after the
    /// occasion was found (bug hunt ADVE-3).
    pub(super) fn stands(&self, why: &str, occurred: i64) -> Answer<bool> {
        if self.bound()?.read(|scoped| scoped.handle().turned_off())? {
            return Ok(false);
        }
        let options = self.options()?;
        Ok(match why {
            RESET => after_reset_on(&options),
            SLOT => {
                let mut still = false;
                for minute in picked(&options) {
                    still |= occurrence(occurred as f64, 0, minute, self.inner.local.as_ref())
                        .map_err(Raised::new)?
                        == occurred;
                }
                still
            }
            _ => true,
        })
    }
}
