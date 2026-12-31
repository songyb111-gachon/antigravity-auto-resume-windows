//! Windows-owned prompts. Run on a dedicated STA so the owner's pump stays live.
use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST,
                FOS_FORCEFILESYSTEM, FOS_OVERWRITEPROMPT, FOS_PICKFOLDERS, FileOpenDialog,
                FileSaveDialog, IFileDialog, IFileOpenDialog, IShellItem, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{IDOK, IDYES, MB_OK, MB_YESNO, MessageBoxW},
        },
    },
    core::{HSTRING, PCWSTR},
};
pub enum Native {
    File {
        title: String,
        save_as: Option<String>,
        folder: bool,
    },
    /// Files that are there already, any number of them, of one kind: `kind` is what it is called, `patterns` as
    /// "*.png;*.jpg".
    Files {
        title: String,
        kind: String,
        patterns: String,
    },
    Message {
        title: String,
        text: String,
        question: bool,
    },
}
#[derive(Debug)]
pub enum Picked {
    File(PathBuf),
    Files(Vec<PathBuf>),
    Yes,
    No,
    Cancelled,
}
impl Native {
    pub fn ask(self, owner: isize) -> Picked {
        self.run(HWND(owner as *mut _)).unwrap_or(Picked::Cancelled)
    }
    fn run(self, owner: HWND) -> windows::core::Result<Picked> {
        let _sta = crate::ui::Apartment::enter().map_err(|_| windows::core::Error::empty())?;
        // SAFETY: all COM values are apartment-local. Shell strings stay alive through each call.
        // GetDisplayName allocates with the task allocator and is freed before leaving the apartment.
        unsafe {
            match self {
                Native::Message {
                    title,
                    text,
                    question,
                } => {
                    let r = MessageBoxW(
                        Some(owner),
                        &HSTRING::from(text),
                        &HSTRING::from(title),
                        if question { MB_YESNO } else { MB_OK },
                    );
                    Ok(if r == IDYES || r == IDOK {
                        Picked::Yes
                    } else if r.0 == 0 {
                        Picked::Cancelled
                    } else {
                        Picked::No
                    })
                }
                Native::File {
                    title,
                    save_as,
                    folder,
                } => {
                    let dialog = configure(title, save_as, folder)?;
                    dialog.Show(Some(owner))?;
                    Ok(Picked::File(path(&dialog.GetResult()?)?))
                }
                Native::Files {
                    title,
                    kind,
                    patterns,
                } => {
                    let dialog = several(title, kind, patterns)?;
                    dialog.Show(Some(owner))?;
                    let chosen = dialog.GetResults()?;
                    (0..chosen.GetCount()?)
                        .map(|i| path(&chosen.GetItemAt(i)?))
                        .collect::<windows::core::Result<_>>()
                        .map(Picked::Files)
                }
            }
        }
    }
}

/// The file's name, whole: a letter that is half of one keeps it from being another file's.
fn path(item: &IShellItem) -> windows::core::Result<PathBuf> {
    // SAFETY: the name is the task allocator's and ours, let go once after it was copied.
    unsafe {
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let name = OsString::from_wide(raw.as_wide());
        CoTaskMemFree(Some(raw.0.cast()));
        Ok(name.into())
    }
}
fn several(
    title: String,
    kind: String,
    patterns: String,
) -> windows::core::Result<IFileOpenDialog> {
    // SAFETY: the caller entered the apartment, and the shell copies the
    // strings and filter before their backing storage goes away.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        let (kind, patterns) = (HSTRING::from(kind), HSTRING::from(patterns));
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: PCWSTR(kind.as_ptr()),
            pszSpec: PCWSTR(patterns.as_ptr()),
        }])?;
        dialog.SetFileTypeIndex(1)?;
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST,
        )?;
        Ok(dialog)
    }
}

fn configure(
    title: String,
    save_as: Option<String>,
    folder: bool,
) -> windows::core::Result<IFileDialog> {
    // SAFETY: the caller entered the apartment, and the shell copies the
    // strings and filter before their backing storage goes away.
    unsafe {
        let class = if save_as.is_some() {
            FileSaveDialog
        } else {
            FileOpenDialog
        };
        let dialog: IFileDialog = CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        let mut opts = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
        if folder {
            opts |= FOS_PICKFOLDERS
        }
        // DashboardMaintenance.ExportDiagnostics rejects existing paths
        // itself. Never offer to replace a file on its behalf.
        if save_as.as_ref().is_some_and(|name| name.ends_with(".json")) && !folder {
            opts &= !FOS_OVERWRITEPROMPT;
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: windows::core::w!("JSON (*.json)"),
                pszSpec: windows::core::w!("*.json"),
            }])?;
            dialog.SetFileTypeIndex(1)?;
            dialog.SetDefaultExtension(windows::core::w!("json"))?;
        }
        dialog.SetOptions(opts)?;
        if let Some(name) = save_as {
            dialog.SetFileName(&HSTRING::from(name))?
        }
        Ok(dialog)
    }
}
impl Native {
    /// Read the configured shell object's flags and filter index before Show.
    #[doc(hidden)]
    pub fn file_options(self) -> Option<(bool, bool, bool, u32)> {
        let Self::File {
            title,
            save_as,
            folder,
        } = self
        else {
            return None;
        };
        let _sta = crate::ui::Apartment::enter().ok()?;
        let dialog = configure(title, save_as, folder).ok()?;
        // SAFETY: the interface is alive in its creating apartment.
        unsafe {
            let flags = dialog.GetOptions().ok()?;
            Some((
                flags.contains(FOS_FORCEFILESYSTEM),
                flags.contains(FOS_OVERWRITEPROMPT),
                flags.contains(FOS_PICKFOLDERS),
                dialog.GetFileTypeIndex().ok()?,
            ))
        }
    }
}

/// Made and asked, never shown.
#[test]
fn the_picture_prompt_takes_several_files_that_are_there() {
    let _sta = crate::ui::Apartment::enter().unwrap();
    let dialog = several("Add".into(), "Pictures".into(), "*.png;*.jpg".into()).unwrap();
    // SAFETY: the interface is alive in its creating apartment.
    let (flags, filter) = unsafe {
        (
            dialog.GetOptions().unwrap(),
            dialog.GetFileTypeIndex().unwrap(),
        )
    };
    assert!(flags.contains(FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM));
    assert!(!flags.contains(FOS_PICKFOLDERS));
    assert_eq!(filter, 1);
}
