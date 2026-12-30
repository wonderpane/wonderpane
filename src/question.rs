// La question courte : une petite fenêtre ouverte par un clic sur le compagnon. La réponse arrive en bulle.
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ia::{self, Reglage};
use crate::langue::tr;

/// Clic sur le compagnon.
pub const WM_QUESTION: u32 = WM_APP + 43;
const EM_SETLIMITTEXT: u32 = 0xC5;

static FENETRE: AtomicIsize = AtomicIsize::new(0);
static CHAMP: AtomicIsize = AtomicIsize::new(0);
static PRINCIPALE: AtomicIsize = AtomicIsize::new(0);

fn h(v: &AtomicIsize) -> Option<HWND> {
    Some(v.load(Ordering::SeqCst)).filter(|&v| v != 0).map(|v| HWND(v as *mut _))
}

pub fn poignee() -> Option<HWND> {
    h(&FENETRE)
}

/// Ne fait rien tant que l'IA connectée est éteinte : le clic reste un jeu avec le chat.
pub unsafe fn ouvrir(principale: HWND) {
    let r = Reglage::charger();
    if !r.actif {
        return;
    }
    if let Some(f) = poignee() {
        let _ = SetForegroundWindow(f);
        return;
    }
    PRINCIPALE.store(principale.0 as isize, Ordering::SeqCst);
    let Ok(module) = GetModuleHandleW(None) else { return };
    let inst: HINSTANCE = module.into();
    let classe = HSTRING::from(format!("{}Question", crate::nom::NOM));
    let wc = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: inst,
        lpszClassName: PCWSTR(classe.as_ptr()),
        hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as *mut _),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let titre = HSTRING::from(tr("Ask your companion", "Demandez à votre compagnon"));
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
    let Ok(f) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, &classe, &titre, style, 0, 0, 1, 1, None, None, Some(inst), None) else { return };
    FENETRE.store(f.0 as isize, Ordering::SeqCst);

    let k = GetDpiForWindow(f) as f32 / 96.0;
    let px = |v: i32| (v as f32 * k) as i32;
    let police = CreateFontW(-px(14), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Segoe UI"));
    SetPropW(f, w!("police"), Some(HANDLE(police.0))).ok();
    let creer = |classe: PCWSTR, texte: &str, style: u32, x: i32, y: i32, l: i32, ht: i32, id: usize| {
        let c = CreateWindowExW(WINDOW_EX_STYLE(0), classe, &HSTRING::from(texte), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style), px(x), px(y), px(l), px(ht), Some(f), Some(HMENU(id as *mut _)), Some(inst), None).unwrap_or_default();
        SendMessageW(c, WM_SETFONT, Some(WPARAM(police.0 as usize)), Some(LPARAM(1)));
        c
    };
    let champ = creer(w!("EDIT"), "", WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32, 12, 12, 320, 26, 10);
    CHAMP.store(champ.0 as isize, Ordering::SeqCst);
    SendMessageW(champ, EM_SETLIMITTEXT, Some(WPARAM(ia::QUESTION_MAX)), None);
    creer(w!("BUTTON"), tr("Ask", "Demander"), WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32, 340, 11, 90, 28, IDOK.0 as usize);
    let hote = ia::adresse(&r.adresse).map(|a| a.hote).unwrap_or_else(|_| "?".into());
    let aide = format!("{} {hote} · {} {}", tr("Sent to", "Envoyé à"), r.plafond, tr("questions a day at most", "questions par jour au plus"));
    creer(w!("STATIC"), &aide, 0, 12, 46, 418, 20, 0);

    // Près du curseur, donc du compagnon, sans sortir de l'écran.
    let mut p = POINT::default();
    let _ = GetCursorPos(&mut p);
    let mut cadre = RECT { left: 0, top: 0, right: px(442), bottom: px(74) };
    let _ = AdjustWindowRectEx(&mut cadre, style, false, WS_EX_TOOLWINDOW);
    let (l, ht) = (cadre.right - cadre.left, cadre.bottom - cadre.top);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut mi);
    let z = mi.rcWork;
    let x = (p.x - l / 2).clamp(z.left, (z.right - l).max(z.left));
    let y = (p.y - ht - px(60)).clamp(z.top, (z.bottom - ht).max(z.top));
    let _ = SetWindowPos(f, None, x, y, l, ht, SWP_NOZORDER);
    let _ = ShowWindow(f, SW_SHOW);
    let _ = SetForegroundWindow(f);
    let _ = SetFocus(Some(champ));
}

/// Entrée envoie, Échap ferme (à appeler dans la boucle de messages).
pub unsafe fn filtrer(msg: &MSG) -> bool {
    poignee().is_some_and(|f| IsDialogMessageW(f, msg).as_bool())
}

/// La réponse, en bulle.
pub unsafe fn repondre(principale: HWND) {
    if let Some(t) = ia::reponse() {
        crate::message::apporter(principale, &t);
    }
}

unsafe extern "system" fn procedure(f: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND if wp.0 & 0xFFFF == IDOK.0 as usize => {
            let mut t = [0u16; 512];
            let n = h(&CHAMP).map(|c| GetWindowTextW(c, &mut t)).unwrap_or(0).max(0) as usize;
            if let (Some(q), Some(p)) = (crate::message::nettoyer(&String::from_utf16_lossy(&t[..n]), ia::QUESTION_MAX), h(&PRINCIPALE)) {
                let _ = DestroyWindow(f);
                let attente = ia::lancer(q, p);
                crate::message::apporter(p, &attente);
            }
            LRESULT(0)
        }
        WM_COMMAND if wp.0 & 0xFFFF == IDCANCEL.0 as usize => {
            let _ = DestroyWindow(f);
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC => {
            SetBkMode(HDC(wp.0 as *mut _), TRANSPARENT);
            LRESULT(GetSysColorBrush(COLOR_WINDOW).0 as isize)
        }
        WM_DESTROY => {
            FENETRE.store(0, Ordering::SeqCst);
            CHAMP.store(0, Ordering::SeqCst);
            if let Ok(police) = RemovePropW(f, w!("police")) {
                let _ = DeleteObject(HGDIOBJ(police.0));
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(f, msg, wp, lp),
    }
}
