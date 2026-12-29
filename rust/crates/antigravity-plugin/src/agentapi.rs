//! What the app offers a sidecar to send with. Its launcher `agentapi.bat` only has to be there, as the first thing its name
//! finds (`shutil.which`). Started is the language server itself: a batch file would hand our words to a shell.
use super::{desktop::Tree, win};
use antigravity_io::relay::child::Launcher;
use std::{
    env,
    path::{Path, PathBuf},
};

/// What Python takes where Windows' own list is missing or empty.
const KINDS: &str = ".COM;.EXE;.BAT;.CMD;.VBS;.JS;.WS;.MSC";

/// `None` where a list cannot be read as text. The two lists only say where to look and are told to nobody.
pub fn wrapper() -> Option<bool> {
    if !win::has_address()? {
        return Some(false);
    }
    let kinds = match env::var_os("PATHEXT").filter(|list| !list.is_empty()) {
        Some(list) => list.into_string().ok()?,
        None => KINDS.to_owned(),
    };
    let here = env::current_dir().ok()?;
    let path = env::var_os("PATH").unwrap_or_default();
    let found = first(
        std::iter::once(here.clone()).chain(env::split_paths(&path)),
        &kinds,
        |file| file.is_file(),
    );
    Some(found.is_some_and(|file| supplied(&file, &here)))
}

/// The order of `which`: each folder in turn, and in it each kind of program in turn.
fn first(
    mut folders: impl Iterator<Item = PathBuf>,
    kinds: &str,
    there: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let kinds: Vec<&str> = kinds
        .split(';')
        .filter(|kind| !kind.is_empty())
        .map(|kind| kind.trim_end_matches('.'))
        .collect();
    folders.find_map(|folder| {
        kinds
            .iter()
            .map(|kind| folder.join(format!("agentapi{kind}")))
            .find(|file| there(file))
    })
}

/// A file in this program's own folder, or one named from it, is not the app's.
fn supplied(file: &Path, here: &Path) -> bool {
    file.is_absolute()
        && file.parent() != Some(here)
        && file
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("agentapi.bat"))
}

pub fn launcher(tree: &Tree) -> Option<Launcher> {
    if !wrapper()? || !tree.alive()? || !tree.unchanged()? {
        return None;
    }
    Launcher::new(tree.program.clone(), vec!["agentapi".into()])
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOWS: &str = ".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC";

    fn found(files: &[&str], kinds: &str) -> bool {
        let here = Path::new(r"C:\here");
        let folders = [r"C:\here", r"C:\one", r"C:\two"].map(PathBuf::from);
        first(folders.into_iter(), kinds, |file| {
            files
                .iter()
                .any(|name| file.as_os_str().eq_ignore_ascii_case(name))
        })
        .is_some_and(|file| supplied(&file, here))
    }

    #[test]
    fn the_first_program_of_the_name_has_to_be_the_batch_file() {
        assert!(found(&[r"C:\two\agentapi.bat"], WINDOWS));
        assert!(found(&[r"C:\two\agentapi.bat"], KINDS));
        assert!(!found(&[], WINDOWS));
        // Another kind before it, in the same folder or in an earlier one.
        assert!(!found(
            &[r"C:\two\agentapi.bat", r"C:\two\agentapi.exe"],
            WINDOWS
        ));
        assert!(!found(
            &[r"C:\two\agentapi.bat", r"C:\one\agentapi.js"],
            WINDOWS
        ));
        // A later one, or one of no kind, does not stand before it.
        assert!(found(
            &[r"C:\two\agentapi.bat", r"C:\two\agentapi.cmd"],
            WINDOWS
        ));
        assert!(found(
            &[r"C:\one\agentapi.bat", r"C:\two\agentapi.exe"],
            WINDOWS
        ));
        assert!(found(
            &[r"C:\two\agentapi.bat", r"C:\one\agentapi"],
            WINDOWS
        ));
        // This PC's own list decides, and the order in it.
        assert!(!found(&[r"C:\two\agentapi.bat"], ".EXE;.CMD"));
        assert!(!found(
            &[r"C:\two\agentapi.bat", r"C:\two\agentapi.cmd"],
            ".CMD;.BAT"
        ));
        assert!(found(&[r"C:\two\agentapi.bat"], ";.BAT.;"));
        // Ours is not the app's.
        assert!(!found(
            &[r"C:\here\agentapi.bat", r"C:\two\agentapi.bat"],
            WINDOWS
        ));
        assert!(!supplied(
            Path::new("tools\\agentapi.bat"),
            Path::new(r"C:\here")
        ));
    }
}
