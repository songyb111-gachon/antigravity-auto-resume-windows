//! What route A costs the letters, measured with no window: the same words over the same opaque ground, drawn on a
//! target that ignores its alpha (route B, and today's window) and on one whose alpha Windows composes by (route A).

use std::mem::ManuallyDrop;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIAdapter, IDXGIDevice, IDXGISurface};
use windows::core::Interface;

use crate::ui::painter::{Ground, Kit, TextSettings};
use crate::ui::text::{Reading, Setting, Style, Typesetter, Weight};
use crate::ui::{Colour, Drawing, Point, Rect};

const WIDE: u32 = 260;
const HIGH: u32 = 90;

fn drawn(premultiplied: bool, ground: Colour, ink: Colour, scale: f32) -> Vec<[u8; 4]> {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "ko", Reading::LeftToRight);
    let words = |text: &str, size, weight| {
        setter
            .paragraph(text, &Setting::line(Style { size, weight }))
            .unwrap()
    };
    let lines = [
        words(
            "Resume at 07:15 \u{B2E4}\u{C2DC} \u{C2DC}\u{C791}",
            12.0,
            Weight::Regular,
        ),
        words(
            include!("../../../../../car-brand/src/product.in").name,
            16.0,
            Weight::Strong,
        ),
    ];
    let (mut device, mut immediate) = (None, None);
    let desc = D3D11_TEXTURE2D_DESC {
        Width: WIDE,
        Height: HIGH,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..Default::default()
    };
    // SAFETY: calls on interfaces made here, on this thread, with structures of this frame; what is read of the mapped
    // texture is as long as its row says.
    unsafe {
        D3D11CreateDevice(
            None::<&IDXGIAdapter>,
            D3D_DRIVER_TYPE_WARP,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut immediate),
        )
        .unwrap();
        let (device, immediate) = (device.unwrap(), immediate.unwrap());
        let texture = |desc: &D3D11_TEXTURE2D_DESC| -> ID3D11Texture2D {
            let mut made = None;
            device.CreateTexture2D(desc, None, Some(&mut made)).unwrap();
            made.unwrap()
        };
        let target = texture(&desc);
        let context = drawing
            .0
            .d2d
            .CreateDevice(&device.cast::<IDXGIDevice>().unwrap())
            .and_then(|device| device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE))
            .unwrap();
        let bitmap = context
            .CreateBitmapFromDxgiSurface(
                &target.cast::<IDXGISurface>().unwrap(),
                Some(&D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: if premultiplied {
                            D2D1_ALPHA_MODE_PREMULTIPLIED
                        } else {
                            D2D1_ALPHA_MODE_IGNORE
                        },
                    },
                    dpiX: 96.0 * scale,
                    dpiY: 96.0 * scale,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                    colorContext: ManuallyDrop::new(None),
                }),
            )
            .unwrap();
        context.SetTarget(&bitmap);
        let kit = Kit::new(
            &drawing,
            context.cast().unwrap(),
            scale,
            Ground::Opaque,
            TextSettings::Fixed,
        )
        .unwrap();
        kit.frame(|paint| {
            paint.clear(Colour::default());
            paint.fill(Rect::new(0.0, 0.0, 900.0, 900.0), ground);
            for (line, text) in lines.iter().enumerate() {
                paint.text(text, Point::new(6.0, 4.0 + 18.0 * line as f32), ink);
            }
        })
        .unwrap();
        let copy = texture(&D3D11_TEXTURE2D_DESC {
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..desc
        });
        immediate.CopyResource(&copy, &target);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        immediate
            .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .unwrap();
        let pixels = (0..HIGH as usize)
            .flat_map(|row| {
                let start = mapped
                    .pData
                    .cast::<u8>()
                    .add(row * mapped.RowPitch as usize);
                std::slice::from_raw_parts(start.cast::<[u8; 4]>(), WIDE as usize).to_vec()
            })
            .collect();
        immediate.Unmap(&copy, 0);
        pixels
    }
}

/// The design asked whether route A loses the coloured edges of its letters. It does not: over an opaque ground every
/// letter is the same but for one level of 255 in a pixel in a thousand, and wholly opaque, so that nothing behind the
/// window shows in it.
#[test]
fn letters_are_the_same_on_a_window_composed_by_its_alpha() {
    let (light, dark) = (Colour::rgb(0xf2, 0xf4, 0xf7), Colour::rgb(0x1b, 0x1e, 0x24));
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for (ground, ink) in [(light, dark), (dark, light)] {
            let today = drawn(false, ground, ink, scale);
            let composed = drawn(true, ground, ink, scale);
            let coloured = today
                .iter()
                .filter(|[b, g, r, _]| b.abs_diff(*g) > 12 || g.abs_diff(*r) > 12)
                .count();
            assert!(
                coloured > 1000,
                "today's letters have coloured edges: {coloured}"
            );
            let (mut other, mut most) = (0, 0);
            for (today, composed) in today.iter().zip(&composed) {
                let by = (0..3).map(|at| today[at].abs_diff(composed[at])).max();
                most = most.max(by.unwrap_or(0));
                other += usize::from(by > Some(0));
                assert_eq!(composed[3], 255, "the desktop shows through at {scale}");
            }
            assert!(
                most <= 1 && other <= 60,
                "{other} differ, by up to {most}, at {scale}"
            );
        }
    }
}
