//! The client ends its children on exit. A direct child is never a fallback.
use car_bin::{
    argparse,
    cli::{Io, Machine},
    parsers_gen::{MCP, PARSERS},
    roles,
};
use car_control::{
    Control,
    host::{Launched, Raised},
    mcp::{Server, server::Apart},
};
use car_platform::startup;
use host_proc::apart;
use std::{ffi::OsString, io::Read, path::Path};

struct Watcher(apart::Started);

impl Launched for Watcher {
    fn pid(&self) -> u32 {
        self.0.pid()
    }
    fn poll(&mut self) -> Option<i64> {
        self.0.poll().map(i64::from)
    }
}

fn launch(control: &Control) -> Result<Apart, Raised> {
    let home = &control.paths.home;
    let folder = Path::new(home);
    let program = startup::host_program(folder);
    if !folder.is_absolute() || !program.is_file() {
        return Err(Raised::new("OSError", "the watcher is not installed here"));
    }
    let args: Vec<_> = startup::host_argv(home)
        .into_iter()
        .skip(1)
        .map(OsString::from)
        .collect();
    let ends_with_job = control.launch_ends_with_job();
    let process = apart::start(&program, &args, folder)
        .map_err(|err| Raised::new("OSError", err.to_string()))?;
    Ok(Apart {
        process: Box::new(Watcher(process)),
        ends_with_job,
    })
}

pub(crate) fn serve(machine: &Machine, args: &[String], io: &mut Io, input: &mut dyn Read) -> i32 {
    let parsed = match argparse::parse_args(PARSERS, MCP, args) {
        Ok(parsed) => parsed,
        Err(exit) => return roles::shown(exit, io),
    };
    let home = parsed
        .get("home")
        .text()
        .filter(|v| !v.is_empty())
        .map(str::to_owned)
        .or_else(|| car_config::paths::installed_home(&machine.project_root));
    let paths = match machine.paths(home.as_deref()) {
        Ok(paths) => paths,
        Err(error) => {
            io.warn(&error);
            return 1;
        }
    };
    Server::new(&machine.control(paths))
        .with_start_apart(&launch)
        .serve(input, io.out)
}
