//! The graphics device (WINDOW-DESIGN.md 3.4: one for a process, however many windows it has). It is made for the first
//! [`super::device::Canvas`] that draws, shared by those that draw while it lives, and gone with the last of them: a
//! process whose windows are hidden holds none.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct2D::ID2D1Device;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext,
};
use windows::Win32::Graphics::Dxgi::{IDXGIAdapter, IDXGIDevice};
use windows::core::Interface;

use super::device::Driver;
use super::{DrawError, Drawing, Drawn, Step};

/// A device and the two ways it is drawn with.
pub(super) struct Graphics {
    pub(super) d2d: ID2D1Device,
    pub(super) immediate: ID3D11DeviceContext,
    pub(super) device: ID3D11Device,
}

/// The device of each driver that is in use now.
#[derive(Default)]
pub(super) struct Shared {
    hardware: RefCell<Weak<Graphics>>,
    warp: RefCell<Weak<Graphics>>,
}

impl Shared {
    fn of(&self, driver: Driver) -> &RefCell<Weak<Graphics>> {
        match driver {
            Driver::Hardware => &self.hardware,
            Driver::Warp => &self.warp,
        }
    }
}

impl Graphics {
    /// The device `drawing`'s canvases draw with, made if there is none, or if the one there is was taken away.
    pub(super) fn of(drawing: &Drawing, driver: Driver) -> Drawn<Rc<Graphics>> {
        let shared = drawing.0.graphics.of(driver);
        if let Some(found) = shared.borrow().upgrade()
            && found.there().is_ok()
        {
            return Ok(found);
        }
        let (device, immediate) = device(driver)?;
        let dxgi: IDXGIDevice = device.cast().step("IDXGIDevice")?;
        // SAFETY: the device was made for Direct2D (BGRA), on this thread.
        let d2d =
            unsafe { drawing.0.d2d.CreateDevice(&dxgi) }.step("ID2D1Factory1.CreateDevice")?;
        let made = Rc::new(Graphics {
            d2d,
            immediate,
            device,
        });
        *shared.borrow_mut() = Rc::downgrade(&made);
        Ok(made)
    }

    /// Whether it still draws: the card, its driver or the session has not gone away under it.
    pub(super) fn there(&self) -> Drawn<()> {
        // SAFETY: a plain question to a device that is held.
        unsafe { self.device.GetDeviceRemovedReason() }.step("GetDeviceRemovedReason")
    }

    /// `lost` is not handed out again. Those that still draw with it find out by themselves.
    pub(super) fn lose(drawing: &Drawing, driver: Driver, lost: &Rc<Graphics>) {
        let shared = &mut *drawing.0.graphics.of(driver).borrow_mut();
        if std::ptr::eq(shared.as_ptr(), Rc::as_ptr(lost)) {
            *shared = Weak::new();
        }
    }
}

fn device(driver: Driver) -> Drawn<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut immediate) = (None, None);
    // SAFETY: two values of this frame are written; no adapter or software module is passed.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            match driver {
                Driver::Hardware => D3D_DRIVER_TYPE_HARDWARE,
                Driver::Warp => D3D_DRIVER_TYPE_WARP,
            },
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
                D3D_FEATURE_LEVEL_10_0,
            ]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut immediate),
        )
    }
    .step("D3D11CreateDevice")?;
    device.zip(immediate).ok_or(DrawError {
        step: "D3D11CreateDevice answered no device",
        code: 0,
    })
}
