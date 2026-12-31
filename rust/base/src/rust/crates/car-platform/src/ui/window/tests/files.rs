//! What OLE would be answered while files are dragged over a window that is never shown.
use super::*;
use crate::ui::{
    clipboard::dropped,
    frame::Sizes,
    window::{
        Hold, Kind, Plan,
        tests::{Book, FAR, alone},
    },
};
use std::cell::RefCell;
use windows::{
    Win32::{
        Foundation::{DV_E_FORMATETC, E_NOTIMPL, HGLOBAL},
        System::{
            Com::{
                IAdviseSink, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM,
                STGMEDIUM_0,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    },
    core::{BOOL, HRESULT},
};

/// A program that drags: these bytes as the list of its files, or something else altogether.
#[implement(IDataObject, Agile = false)]
struct Dragged(Option<Vec<u8>>);
impl IDataObject_Impl for Dragged_Impl {
    fn GetData(&self, _: *const FORMATETC) -> Result<STGMEDIUM> {
        let bytes = self.0.as_ref().ok_or(Error::from_hresult(E_NOTIMPL))?;
        // SAFETY: a block as long as what is put in it, handed over with the medium.
        unsafe {
            let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1))?;
            let to = GlobalLock(block).cast::<u8>();
            to.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
            let _ = GlobalUnlock(block);
            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: STGMEDIUM_0 {
                    hGlobal: HGLOBAL(block.0),
                },
                ..Default::default()
            })
        }
    }
    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
    fn QueryGetData(&self, _: *const FORMATETC) -> HRESULT {
        if self.0.is_some() {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
    fn EnumFormatEtc(&self, _: u32) -> Result<IEnumFORMATETC> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> Result<u32> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
    fn DUnadvise(&self, _: u32) -> Result<()> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
    fn EnumDAdvise(&self) -> Result<IEnumSTATDATA> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
}
const PLACE: POINTL = POINTL { x: 1, y: 1 };
const NO_KEYS: MODIFIERKEYS_FLAGS = MODIFIERKEYS_FLAGS(0);

fn window(book: &Rc<RefCell<Book>>) -> Window {
    let plan = Plan {
        kind: Kind::Main,
        title: "",
        at: FAR,
        sizes: Sizes::new((400., 300.), (0., 0.)),
        framed: None,
    };
    Window::new(plan, book).unwrap()
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn files_are_taken_as_a_copy_and_nothing_else_is() {
    let _alone = alone();
    let book = Rc::new(RefCell::new(Book::default()));
    let window = window(&book);
    let target: IDropTarget = Target {
        window: Rc::downgrade(&window.inner),
        takes: Cell::new(false),
    }
    .into();
    let list = || dropped(&["C:\\a.png", "C:\\b.png"]);
    let link = DROPEFFECT(4);
    let drag = |bytes: Option<Vec<u8>>, may: DROPEFFECT| {
        book.borrow_mut().told.clear();
        let data: IDataObject = Dragged(bytes).into();
        let mut seen = [may; 3];
        // SAFETY: values of this frame, each for the time of its call.
        unsafe {
            target
                .DragEnter(&data, NO_KEYS, PLACE, &mut seen[0])
                .unwrap();
            target.DragOver(NO_KEYS, PLACE, &mut seen[1]).unwrap();
            target.Drop(&data, NO_KEYS, PLACE, &mut seen[2]).unwrap();
        }
        assert!(seen.iter().all(|e| *e == seen[0]), "{seen:?}");
        let files = book.borrow().told.iter().find_map(|e| match e {
            Event::Files(files) => Some(files.clone()),
            _ => None,
        });
        (seen[0], files)
    };
    let (effect, files) = drag(Some(list()), DROPEFFECT_COPY | link);
    assert_eq!(effect, DROPEFFECT_COPY);
    assert_eq!(
        files.unwrap(),
        ["C:\\a.png", "C:\\b.png"].map(PathBuf::from)
    );
    assert_eq!(drag(None, DROPEFFECT_COPY), (DROPEFFECT_NONE, None));
    assert_eq!(drag(Some(list()), link), (DROPEFFECT_NONE, None));
    // A list cut short names what is left of it.
    assert_eq!(
        drag(Some(vec![20, 0, 0]), DROPEFFECT_COPY),
        (DROPEFFECT_COPY, Some(vec![]))
    );
    {
        let _over = Hold::new(&window);
        assert_eq!(drag(Some(list()), DROPEFFECT_COPY), (DROPEFFECT_NONE, None));
    }
    // SAFETY: as above; a source that says nothing of an effect.
    unsafe {
        target
            .DragOver(NO_KEYS, PLACE, std::ptr::null_mut())
            .unwrap()
    };
    drop(window);
    assert_eq!(drag(Some(list()), DROPEFFECT_COPY), (DROPEFFECT_NONE, None));
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn the_place_in_oles_table_is_given_back_with_the_window() {
    let _alone = alone();
    let _apartment = crate::ui::Apartment::enter().unwrap();
    let book = Rc::new(RefCell::new(Book::default()));
    for _ in 0..3 {
        let window = window(&book);
        let inner = window.inner.clone();
        let before = Rc::weak_count(&inner);
        window.take_files().unwrap();
        let handle = window.handle();
        assert!(window.take_files().is_err(), "it is there already");
        assert!(Rc::weak_count(&inner) > before);
        drop(window);
        assert_eq!(Rc::weak_count(&inner), before, "OLE let its target go");
        // SAFETY: a number Windows says is no window any more.
        assert!(unsafe { RevokeDragDrop(handle) }.is_err());
    }
}
