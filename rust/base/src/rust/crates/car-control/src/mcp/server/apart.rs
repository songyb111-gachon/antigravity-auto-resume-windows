//! A host that kills the entire tree of its helpers needs another parent for its watcher.
use super::{Control, Out, Server, Value};
use crate::host::{Launched, Raised};

/// The watcher launched outside this tree and what is known of its own job.
pub struct Apart {
    pub process: Box<dyn Launched>,
    pub ends_with_job: Option<bool>,
}

/// Start the installed watcher for this home outside the client's process tree.
/// Return an error if that cannot be guaranteed. Never fall back to an ordinary child.
pub type StartApart<'a> = dyn Fn(&Control) -> Result<Apart, Raised> + 'a;

impl<'a> Server<'a> {
    /// Only the product row `mcp_apart = "yes"` selects this route.
    pub fn with_start_apart(mut self, launch: &'a StartApart<'a>) -> Self {
        self.apart = Some(launch);
        self
    }

    // Only a direct launch inherits the job of this server.
    pub(super) fn start_watcher(&self) -> Out<(Value, Option<Option<bool>>)> {
        if !matches!(car_config::product_text!(mcp_apart, ""), "yes") {
            return Ok((self.control.start_watcher()?, None));
        }
        let mut job = None;
        let done = self.control.start_watcher_with(|| {
            let Some(launch) = self.apart else {
                return Ok(Err(Raised::refused(
                    "starting outside the app's process tree",
                )));
            };
            Ok(launch(self.control).map(|started| {
                job = started.ends_with_job;
                started.process
            }))
        })?;
        Ok((done, Some(job)))
    }
}
