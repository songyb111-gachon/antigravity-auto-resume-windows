//! New edits supersede pending replies even before the next request leaves.
use super::*;
impl Data {
    pub fn schedule_preview(&mut self, now: u64, payload: String) {
        self.preview_token += 1;
        self.preview = Some((now + 350, payload))
    }
    pub(crate) fn wait(
        &self,
        tick: std::time::Duration,
        elapsed: std::time::Duration,
    ) -> std::time::Duration {
        let deadline = self.preview.as_ref().map_or(tick, |(ms, _)| {
            tick.min(std::time::Duration::from_millis(*ms))
        });
        deadline.saturating_sub(elapsed)
    }
    pub fn preview_due(&mut self, now: u64) {
        if self.preview.as_ref().is_some_and(|(at, _)| now >= *at) {
            let (_, argument) = self.preview.take().unwrap();
            let r = Read::Preview(self.preview_token);
            self.loading.insert(r);
            self.out.push((
                r,
                Call {
                    argument,
                    ..Call::read(r.command())
                },
            ));
        }
    }
}
