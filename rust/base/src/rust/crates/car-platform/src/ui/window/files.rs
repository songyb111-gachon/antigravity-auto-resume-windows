//! Files dropped on a window, as the C# window takes them (`AllowDrop`): the program a person drags from asks what the
//! pointer is over, by OLE, and the answer is a copy or nothing. The window's place in OLE's table, and OLE itself on this
//! thread, are given back as the window goes.
use super::{Event, Inner, Window};
use crate::ui::{Drawn, Step, clipboard::names};
use std::{
    cell::Cell,
    path::PathBuf,
    rc::{Rc, Weak},
};
use windows::{
    Win32::{
        Foundation::{E_UNEXPECTED, HWND, POINTL, S_OK},
        System::{
            Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
            Ole::{
                CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget,
                IDropTarget_Impl, OleInitialize, OleUninitialize, RegisterDragDrop,
                ReleaseStgMedium, RevokeDragDrop,
            },
            SystemServices::MODIFIERKEYS_FLAGS,
        },
        UI::{Input::KeyboardAndMouse::IsWindowEnabled, WindowsAndMessaging::WM_DESTROY},
    },
    core::{Error, Ref, Result, implement},
};

/// This thread's OLE, once more; it stands on the apartment the window's drawing is in.
struct Ole;
impl Ole {
    fn enter() -> Drawn<Ole> {
        // SAFETY: no pointer; a success is paired with the one OleUninitialize of `Drop`, on this thread.
        unsafe { OleInitialize(None) }.step("OleInitialize")?;
        Ok(Ole)
    }
}
impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: pairs the success of `enter`; the window that holds this is of one thread.
        unsafe { OleUninitialize() };
    }
}
struct Taking {
    window: HWND,
    _ole: Ole,
}
impl Drop for Taking {
    fn drop(&mut self) {
        // SAFETY: a window of this thread's that was registered. One that is gone makes the call fail.
        let _ = unsafe { RevokeDragDrop(self.window) };
    }
}

impl Window {
    /// From here on until it is gone, files dropped anywhere on it are [`Event::Files`]. Not while a dialog over it has it
    /// switched off.
    pub fn take_files(&self) -> Drawn<()> {
        let ole = Ole::enter()?;
        let window = self.handle();
        let target: IDropTarget = Target {
            window: Rc::downgrade(&self.inner),
            takes: Cell::new(false),
        }
        .into();
        // SAFETY: a window of this thread's; OLE takes its own count of the target.
        unsafe { RegisterDragDrop(window, &target) }.step("RegisterDragDrop")?;
        let taking = Cell::new(Some(Taking { window, _ole: ole }));
        self.answer_with(Box::new(move |message, _, _| {
            if message == WM_DESTROY {
                drop(taking.take());
            }
            None
        }));
        Ok(())
    }
}

#[implement(IDropTarget, Agile = false)]
struct Target {
    window: Weak<Inner>,
    /// What is dragged over it now is files.
    takes: Cell<bool>,
}
fn wanted() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}
fn holds(data: &IDataObject) -> bool {
    // SAFETY: a question with a structure of this frame.
    unsafe { data.QueryGetData(&wanted()) == S_OK }
}
fn files(data: &IDataObject) -> Vec<PathBuf> {
    // SAFETY: the block that comes back is ours until it is let go, once, after it was read; a source that hands over
    // another medium than was asked for is not read.
    unsafe {
        let Ok(mut held) = data.GetData(&wanted()) else {
            return vec![];
        };
        let found = if held.tymed == TYMED_HGLOBAL.0 as u32 {
            names(held.u.hGlobal)
        } else {
            vec![]
        };
        ReleaseStgMedium(&mut held);
        found
    }
}
impl Target {
    /// Every answer goes through here: a panic of ours stops here (D15).
    fn answer(&self, body: impl FnOnce() -> Result<()>) -> Result<()> {
        car_machine::caught::caught(body, |_| Error::from_hresult(E_UNEXPECTED))
    }
    fn window(&self) -> Option<Rc<Inner>> {
        let window = self.window.upgrade()?;
        // SAFETY: a question about a window.
        unsafe { IsWindowEnabled(window.window.get()) }
            .as_bool()
            .then_some(window)
    }
    /// A copy where files are over it and their program lets them be copied: that is the pointer's look too.
    ///
    /// # Safety
    /// `effect` is null or OLE's own, to be read and written.
    unsafe fn effect(&self, effect: *mut DROPEFFECT) -> bool {
        // SAFETY: as the caller says.
        let Some(effect) = (unsafe { effect.as_mut() }) else {
            return false;
        };
        let copies =
            self.takes.get() && effect.contains(DROPEFFECT_COPY) && self.window().is_some();
        *effect = if copies {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        };
        copies
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.answer(|| {
            self.takes.set(data.as_ref().is_some_and(holds));
            // SAFETY: OLE's own pointer.
            unsafe { self.effect(effect) };
            Ok(())
        })
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        self.answer(|| {
            // SAFETY: OLE's own pointer.
            unsafe { self.effect(effect) };
            Ok(())
        })
    }
    fn DragLeave(&self) -> Result<()> {
        self.takes.set(false);
        Ok(())
    }
    fn Drop(
        &self,
        data: Ref<IDataObject>,
        _: MODIFIERKEYS_FLAGS,
        _: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> Result<()> {
        self.answer(|| {
            self.takes.set(data.as_ref().is_some_and(holds));
            // SAFETY: OLE's own pointer.
            let copies = unsafe { self.effect(effect) };
            self.takes.set(false);
            if copies
                && let Some(window) = self.window()
                && let Some(data) = data.as_ref()
            {
                window.tell(Event::Files(files(data)));
                window.deliver();
            }
            Ok(())
        })
    }
}
#[cfg(test)]
#[path = "tests/files.rs"]
mod tests;
