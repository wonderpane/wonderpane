// Fondu enchaîné au changement de page : l'ancienne image, copiée depuis la fenêtre du fond, est peinte par-dessus
// la nouvelle avec une opacité qui décroît. Rien n'est fait en dehors de ces 0,7 seconde.
use std::cell::RefCell;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, IsWindowVisible};
use windows_numerics::Matrix3x2;

const DUREE: f32 = 0.7;
pub const DECALAGE: Duration = Duration::from_millis(150);

pub struct Voile {
    l: u32,
    h: u32,
    pixels: Vec<u8>,
    image: Option<ID2D1Bitmap>,
    /// Instant où l'ancienne image commence à s'effacer (inconnu tant que les écrans ne sont pas tous prêts).
    pub debut: Option<Instant>,
}

impl Voile {
    pub fn fini(&self) -> bool {
        self.debut.is_some_and(|d| d.elapsed().as_secs_f32() >= DUREE)
    }

    fn opacite(&self) -> f32 {
        let t = self.debut.map_or(0.0, |d| Instant::now().saturating_duration_since(d).as_secs_f32() / DUREE).clamp(0.0, 1.0);
        1.0 - t * t * (3.0 - 2.0 * t)
    }
}

thread_local! {
    static COURANT: RefCell<Option<Voile>> = const { RefCell::new(None) };
}

/// Ce que la fenêtre montre en ce moment.
pub unsafe fn capturer(hwnd: HWND) -> Option<Voile> {
    let mut r = RECT::default();
    if !IsWindowVisible(hwnd).as_bool() || GetClientRect(hwnd, &mut r).is_err() {
        return None;
    }
    let (l, h) = (r.right, r.bottom);
    if l <= 0 || h <= 0 {
        return None;
    }
    let infos = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: l, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
        ..Default::default()
    };
    let memoire = CreateCompatibleDC(None);
    let mut bits = std::ptr::null_mut();
    let mut pixels = None;
    if let Ok(dib) = CreateDIBSection(Some(memoire), &infos, DIB_RGB_COLORS, &mut bits, None, 0) {
        let avant = SelectObject(memoire, dib.into());
        // 2 = PW_RENDERFULLCONTENT : ce que le compositeur affiche, Direct2D compris.
        if PrintWindow(hwnd, memoire, PRINT_WINDOW_FLAGS(2)).as_bool() {
            let _ = GdiFlush();
            pixels = Some(std::slice::from_raw_parts(bits as *const u8, (l * h * 4) as usize).to_vec());
        }
        SelectObject(memoire, avant);
        let _ = DeleteObject(dib.into());
    }
    let _ = DeleteDC(memoire);
    Some(Voile { l: l as u32, h: h as u32, pixels: pixels?, image: None, debut: None })
}

/// Le voile de l'écran qu'on va dessiner.
pub fn confier(v: Option<Voile>) {
    COURANT.with(|c| *c.borrow_mut() = v);
}

pub fn reprendre() -> Option<Voile> {
    COURANT.with(|c| c.borrow_mut().take())
}

/// Dernière couche de chaque page, juste avant EndDraw.
pub unsafe fn poser(rt: &ID2D1RenderTarget) {
    COURANT.with(|c| {
        let mut c = c.borrow_mut();
        let Some(v) = c.as_mut() else { return };
        if v.image.is_none() {
            let p = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            v.image = rt.CreateBitmap(D2D_SIZE_U { width: v.l, height: v.h }, Some(v.pixels.as_ptr().cast()), v.l * 4, &p).ok();
            v.pixels = Vec::new();
        }
        if let Some(image) = &v.image {
            let s = rt.GetSize();
            rt.SetTransform(&Matrix3x2::identity());
            let tout = D2D_RECT_F { left: 0.0, top: 0.0, right: s.width, bottom: s.height };
            rt.DrawBitmap(image, Some(&tout), v.opacite(), D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
    });
}
