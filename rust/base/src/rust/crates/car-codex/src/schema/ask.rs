//! The schema asked of the engine: `Asked`, `ask_schema` and `ask_schema_with`, on an empty scratch home.

use super::*;

/// How one schema child ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ran {
    /// It ended with exit 0.
    Done,
    /// It ended on its own with another exit: that form is refused, and the other may be asked.
    Refused,
    /// It could not be started, could not be watched, or was ended when the request's time ran out.
    Lost,
}

/// One schema child, console-less, nothing read of its output, ended at `until` if it is still running then.
fn ran(
    system: &dyn crate::system::System,
    argv: Vec<String>,
    cwd: &Path,
    env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
    until: Instant,
) -> Ran {
    let spawn = Spawn::new(argv).with_env(env).with_cwd(cwd).with_streams(
        Stream::Null,
        Stream::Null,
        Stream::Null,
    );
    let Ok(mut child) = crate::pairing::start_engine(system, &spawn, cfg!(test)) else {
        return Ran::Lost;
    };
    match crate::wait::until(&mut child, until) {
        Ok(Some(status)) if status.success() => Ran::Done,
        Ok(Some(_)) => Ran::Refused,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            Ran::Lost
        }
    }
}

/// The backend's environment (C10) with CODEX_HOME the scratch home.
fn scratch_environment(
    backend: &Backend,
    home: &Path,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    let mut env = backend.environment();
    let key = std::ffi::OsString::from(car_config::names::ENV_CODEX_HOME);
    for slot in &mut env {
        if slot.0 == key {
            slot.1 = home.as_os_str().to_owned();
        }
    }
    env
}

/// What [`ask_schema`] found, with how (for the tests and the measurement): the verdict, whether a form was taken, and
/// whether that was the `--experimental` one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    pub verdict: &'static str,
    pub answered: bool,
    pub experimental: bool,
}

/// `ask_schema(backend)`: the engine's schema asked on an empty scratch Codex home under the temporary folder (never
/// the backend's own home), the folder removed after; the `protocol_queue_add_method` verdict.
pub fn ask_schema(backend: &Backend) -> Asked {
    ask_schema_with(backend, |_| ()).0
}

/// [`ask_schema`], and what `read` makes of the document where one was read before the scratch folder is removed (the
/// MQR probe's finer look at the same document: which of the add's names are listed). `read` sees the document and
/// nothing else; the verdict is the same one `ask_schema` gives.
pub fn ask_schema_with<T>(backend: &Backend, read: impl FnOnce(&Value) -> T) -> (Asked, Option<T>) {
    let mut asked = Asked {
        verdict: UNAVAILABLE,
        answered: false,
        experimental: false,
    };
    let mut read = Some(read);
    let mut seen = None;
    let Ok(scratch) = mkdtemp("car-schema-") else {
        return (asked, None);
    };
    let home = scratch.join("codex-home");
    // Seat nufix2 (REVIEW-nu11 NU11R-3): one CHILD_SECONDS for the whole request (design 1.2, 1.11), both forms within
    // it; the plain form is asked only where the first ENDED refusing - one killed at the cap is UNAVAILABLE.
    let until = Instant::now() + Duration::from_secs_f64(CHILD_SECONDS);
    if std::fs::create_dir(&home).is_ok() {
        let env = scratch_environment(backend, &home);
        for (form, experimental) in [("schema", true), ("schema-again", false)] {
            let out = scratch.join(form);
            if std::fs::create_dir(&out).is_err() {
                break;
            }
            let mut argv = backend.argv();
            argv.extend(
                SCHEMA_ARGUMENTS
                    .iter()
                    .filter(|word| experimental || **word != "--experimental")
                    .map(|word| (*word).to_owned()),
            );
            argv.push(out.to_string_lossy().into_owned());
            match ran(backend.system.as_ref(), argv, &scratch, env.clone(), until) {
                Ran::Done => {}
                Ran::Refused => continue,
                Ran::Lost => break,
            }
            asked.answered = true;
            asked.experimental = experimental;
            if let Ok(Some(document)) = schema_of(&out) {
                asked.verdict = queue_add_verdict(&document);
                if let Some(read) = read.take() {
                    seen = Some(read(&document));
                }
            }
            break;
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    (asked, seen)
}
