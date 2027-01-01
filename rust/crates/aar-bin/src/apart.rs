//! Replace `mod apart` with `use host_proc::apart` when the Windows starter lands.
use std::{ffi::OsString, io, path::Path};

pub enum Started {}
impl Started {
    pub fn pid(&self) -> u32 {
        match *self {}
    }
    pub fn poll(&mut self) -> Option<i64> {
        match *self {}
    }
}

pub fn start(_: &Path, _: &[OsString], _: &Path) -> io::Result<Started> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "independent watcher start is unavailable",
    ))
}
