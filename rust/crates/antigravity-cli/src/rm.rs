// Share the Windows boundary without adding a crate dependency to this adapter.
#[allow(dead_code)] // Only the installer needs the full process list.
#[path = "../../host-proc/src/rm.rs"]
mod shared;
pub(crate) use shared::is_held;
