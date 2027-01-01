//! A named executable wins alone, even when it cannot be approved.
#[cfg(test)]
mod tests;
use aar_product::BoundFinder;
use antigravity_cli::Program;
use host_proc::trust::{Trust, Verdict};
use std::{
    env,
    ffi::OsString,
    fs::File,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) fn approved(named: Option<PathBuf>) -> BoundFinder {
    Arc::new(move |state| {
        let named = choice(named.as_deref(), env::var_os(product_names::ENV_CODEX_EXE));
        let profile = PathBuf::from(env::var_os("USERPROFILE")?);
        let local = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default());
        let path = env::var_os("PATH").unwrap_or_default();
        select(
            named.as_deref(),
            state,
            &profile,
            &local,
            path,
            approved_image,
        )
        .map(Arc::new)
    })
}

fn choice(named: Option<&Path>, configured: Option<OsString>) -> Option<PathBuf> {
    named
        .map(Path::to_owned)
        .or_else(|| configured.filter(|s| !s.is_empty()).map(PathBuf::from))
}

fn approved_image(path: &Path, _: &File) -> bool {
    Trust::default().check(path, product_names::APP_EXE, "Google LLC") == Verdict::Trusted
}

fn select(
    named: Option<&Path>,
    state: &Path,
    profile: &Path,
    local: &Path,
    path: OsString,
    approve: impl Fn(&Path, &File) -> bool + Send + Sync + 'static,
) -> Option<Program> {
    match named {
        Some(path) => Program::named(path, profile, state, approve),
        None => Program::locate(local, path.to_str()?, profile, state, approve),
    }
}
