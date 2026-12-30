// Le chat messager : il apporte un petit parchemin quand un problème apparaît, puis quand il est réglé.
// Un clic ouvre la page concernée, un second le range.
//
// Ajouter une source : une fonction qui remplit une liste d'`Alerte`, appelée dans `relever`.
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{Config, AUCUNE, PERFS, SUIVI};

const PAR_HEURE: usize = 3;
const AFFICHAGE: Duration = Duration::from_secs(45);
/// Message envoyé à la fenêtre principale : `wp` = page à ouvrir.
pub const WM_OUVRIR: u32 = WM_APP + 41;
/// Message d'essai.
pub const WM_ESSAI: u32 = WM_APP + 42;

#[derive(Clone, PartialEq, Debug)]
pub struct Alerte {
    pub cle: String,
    pub texte: String,
    pub panne: bool,
    pub page: u8,
}

fn disques_pleins(v: &mut Vec<Alerte>) {
    let lecteurs = unsafe { GetLogicalDrives() };
    for i in 0..26 {
        if lecteurs & (1 << i) == 0 {
            continue;
        }
        let lettre = (b'A' + i as u8) as char;
        let racine = HSTRING::from(format!("{lettre}:\\"));
        let (mut libre, mut total) = (0u64, 0u64);
        unsafe {
            // 3 = disque fixe : ni clé USB, ni partage réseau.
            if GetDriveTypeW(&racine) != 3 || GetDiskFreeSpaceExW(&racine, None, Some(&mut total), Some(&mut libre)).is_err() {
                continue;
            }
        }
        if total > 0 && libre < (total / 20).min(20 << 30) {
            v.push(Alerte { cle: format!("disque:{lettre}"), texte: if crate::langue::anglais() { format!("Drive {lettre}: is almost full.") } else { format!("Le disque {lettre}: est presque plein.") }, panne: false, page: PERFS });
        }
    }
}

/// Tout ce qui ne va pas en ce moment.
fn relever() -> Vec<Alerte> {
    #[allow(unused_mut)]
    let mut v: Vec<Alerte> = Vec::new();
    #[cfg(feature = "perso")]
    v.extend(crate::suivi::alertes().into_iter().map(|(cle, texte, panne)| Alerte { cle, texte, panne, page: SUIVI }));
    disques_pleins(&mut v);
    v
}

static VUES: Mutex<Vec<Alerte>> = Mutex::new(Vec::new());
static ACTIF: AtomicBool = AtomicBool::new(false);
static FIL: OnceLock<std::thread::Thread> = OnceLock::new();

/// Dernier relevé (vide tant que la lecture n'a pas tourné).
pub fn vues() -> Vec<Alerte> {
    VUES.lock().map(|v| v.clone()).unwrap_or_default()
}

/// Démarre ou endort le relevé, fait dans son propre fil.
pub fn activer(oui: bool) {
    if ACTIF.swap(oui, Ordering::SeqCst) == oui {
        return;
    }
    if let Some(f) = FIL.get() {
        f.unpark();
    } else if oui {
        let h = std::thread::spawn(|| loop {
            if !ACTIF.load(Ordering::SeqCst) {
                std::thread::park();
                continue;
            }
            // Laisse à la page Suivi le temps de sa première lecture.
            std::thread::park_timeout(Duration::from_secs(20));
            let v = relever();
            if let Ok(mut x) = VUES.lock() {
                *x = v;
            }
        });
        let _ = FIL.set(h.thread().clone());
    }
}

/// La file des messages : un par problème, jamais répété tant qu'il dure.
#[derive(Default)]
pub struct File {
    connus: Vec<Alerte>,
    attente: VecDeque<Alerte>,
    envois: VecDeque<Instant>,
    annonces: Vec<String>,
}

impl File {
    pub fn observer(&mut self, actuelles: &[Alerte]) {
        for a in actuelles {
            if !self.connus.iter().any(|c| c.cle == a.cle) {
                // Revenu avant qu'on ait dit « réglé » : le premier message tient toujours.
                let regle = format!("ok:{}", a.cle);
                match self.attente.iter().position(|x| x.cle == regle) {
                    Some(i) => {
                        self.attente.remove(i);
                        self.annonces.push(a.cle.clone());
                    }
                    None => self.attente.push_back(a.clone()),
                }
            }
        }
        for c in &self.connus {
            if actuelles.iter().any(|a| a.cle == c.cle) {
                continue;
            }
            // Réglé avant d'avoir été annoncé : rien à dire.
            self.attente.retain(|a| a.cle != c.cle);
            if let Some(i) = self.annonces.iter().position(|k| *k == c.cle) {
                self.annonces.remove(i);
                let sujet = c.texte.trim_end_matches('.');
                self.attente.push_back(Alerte { cle: format!("ok:{}", c.cle), texte: format!("{} ({sujet})", crate::langue::tr("Fixed.", "C'est réglé.")), panne: false, page: c.page });
            }
        }
        self.connus = actuelles.to_vec();
    }

    /// Le prochain message à montrer, dans la limite de 3 par heure (une panne passe toujours, et d'abord).
    pub fn suivant(&mut self, maintenant: Instant) -> Option<Alerte> {
        while self.envois.front().map(|t| maintenant.duration_since(*t) >= Duration::from_secs(3600)).unwrap_or(false) {
            self.envois.pop_front();
        }
        let i = self.attente.iter().position(|a| a.panne).or_else(|| (self.envois.len() < PAR_HEURE && !self.attente.is_empty()).then_some(0))?;
        let a = self.attente.remove(i)?;
        if !a.panne {
            self.envois.push_back(maintenant);
        }
        if !a.cle.starts_with("ok:") {
            self.annonces.push(a.cle.clone());
        }
        Some(a)
    }
}

pub fn heures_calmes(c: &Config, heure: u8) -> bool {
    let (d, f) = (c.calme_debut, c.calme_fin);
    if d <= f {
        heure >= d && heure < f
    } else {
        heure >= d || heure < f
    }
}

// ---------------------------------------------------------------- le parchemin

struct Parchemin {
    texte: String,
    page: u8,
    principale: HWND,
    ouvert: bool,
    /// Taille à 96 points par pouce, selon la longueur du texte.
    taille: (i32, i32),
}

thread_local! {
    static MOT: std::cell::RefCell<Option<(HWND, Parchemin, Instant)>> = const { std::cell::RefCell::new(None) };
}

pub unsafe fn chat_visible() -> bool {
    chat().is_some()
}

unsafe fn chat() -> Option<(HWND, RECT)> {
    let h = FindWindowW(crate::nom::CHAT, None).ok()?;
    let mut r = RECT::default();
    let _ = GetWindowRect(h, &mut r);
    IsWindowVisible(h).as_bool().then_some((h, r))
}

unsafe extern "system" fn procedure(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let mut r = RECT::default();
            let _ = GetClientRect(h, &mut r);
            let k = GetDpiForWindow(h) as f32 / 96.0;
            let px = |v: f32| (v * k) as i32;
            let fond = CreateSolidBrush(COLORREF(0x00B8DEF1));
            let bord = CreatePen(PS_SOLID, px(3.0), COLORREF(0x003A6E9C));
            let (ancien_fond, ancien_bord) = (SelectObject(dc, fond.into()), SelectObject(dc, bord.into()));
            let _ = RoundRect(dc, 1, 1, r.right - 1, r.bottom - 1, px(22.0), px(22.0));
            let police = police(px(17.0));
            let ancienne = SelectObject(dc, police.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0x000E1B2B));
            let texte = MOT.with(|m| m.borrow().as_ref().map(|x| x.1.texte.clone())).unwrap_or_default();
            let mut t: Vec<u16> = texte.encode_utf16().collect();
            let mut zone = RECT { left: px(16.0), top: px(12.0), right: r.right - px(16.0), bottom: r.bottom - px(10.0) };
            DrawTextW(dc, &mut t, &mut zone, DT_WORDBREAK | DT_CENTER | DT_END_ELLIPSIS);
            SelectObject(dc, ancienne);
            SelectObject(dc, ancien_fond);
            SelectObject(dc, ancien_bord);
            let _ = DeleteObject(police.into());
            let _ = DeleteObject(fond.into());
            let _ = DeleteObject(bord.into());
            let _ = EndPaint(h, &ps);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            // Premier clic : ouvrir la page. Second : ranger.
            let suite = MOT.with(|m| {
                let mut m = m.borrow_mut();
                let x = m.as_mut()?;
                // Sans page à ouvrir (message d'un programme, réponse) : un clic range.
                if x.1.ouvert || x.1.page == AUCUNE {
                    return None;
                }
                x.1.ouvert = true;
                x.2 = Instant::now();
                Some((x.1.principale, x.1.page))
            });
            match suite {
                Some((p, page)) => {
                    let _ = PostMessageW(Some(p), WM_OUVRIR, WPARAM(page as usize), LPARAM(0));
                }
                None => ranger(),
            }
            LRESULT(0)
        }
        WM_TIMER => {
            suivre();
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(h, msg, wp, lp),
    }
}

unsafe fn police(taille: i32) -> HFONT {
    CreateFontW(-taille, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, w!("Cambria"))
}

/// Taille du parchemin : 300 × 78 pour un texte court, plus grand pour un long.
unsafe fn mesurer(texte: &str) -> (i32, i32) {
    let l = if texte.chars().count() > 90 { 360 } else { 300 };
    let dc = GetDC(None);
    let police = police(17);
    let ancienne = SelectObject(dc, police.into());
    let mut t: Vec<u16> = texte.encode_utf16().collect();
    let mut zone = RECT { right: l - 32, ..Default::default() };
    DrawTextW(dc, &mut t, &mut zone, DT_WORDBREAK | DT_CENTER | DT_CALCRECT);
    SelectObject(dc, ancienne);
    let _ = DeleteObject(police.into());
    ReleaseDC(None, dc);
    (l, (zone.bottom + 26).clamp(78, 420))
}

pub fn ranger() {
    let h = MOT.with(|m| m.borrow_mut().take()).map(|x| x.0);
    if let Some(h) = h {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

pub fn affiche() -> bool {
    MOT.with(|m| m.borrow().is_some())
}

/// Pose le parchemin au-dessus du chat. Ne fait rien si le chat n'est pas visible.
pub unsafe fn montrer(principale: HWND, a: &Alerte) -> bool {
    ranger();
    let Some((_, place)) = chat() else { return false };
    let Ok(module) = GetModuleHandleW(None) else { return false };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: module.into(),
        lpszClassName: crate::nom::PARCHEMIN,
        hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let Ok(h) = CreateWindowExW(ex, wc.lpszClassName, crate::nom::MESSAGE_TITRE, WS_POPUP, place.left, place.top, 1, 1, None, None, Some(module.into()), None) else { return false };
    MOT.with(|m| *m.borrow_mut() = Some((h, Parchemin { texte: a.texte.clone(), page: a.page, principale, ouvert: false, taille: mesurer(&a.texte) }, Instant::now())));
    suivre();
    let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    SetTimer(Some(h), 1, 120, None);
    true
}

/// À appeler régulièrement : le parchemin suit le chat, disparaît avec lui ou au bout d'un moment.
pub unsafe fn suivre() {
    let Some((h, age, taille)) = MOT.with(|m| m.borrow().as_ref().map(|x| (x.0, x.2.elapsed(), x.1.taille))) else { return };
    let Some((_, place)) = chat().filter(|_| age < AFFICHAGE) else {
        ranger();
        return;
    };
    let k = GetDpiForWindow(h) as f32 / 96.0;
    let (l, ht) = ((taille.0 as f32 * k) as i32, (taille.1 as f32 * k) as i32);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromRect(&place, MONITOR_DEFAULTTONEAREST), &mut mi);
    let x = ((place.left + place.right) / 2 - l / 2).clamp(mi.rcWork.left, mi.rcWork.right - l);
    let y = (place.top - ht).max(mi.rcWork.top);
    let region = CreateRoundRectRgn(0, 0, l + 1, ht + 1, (22.0 * k) as i32, (22.0 * k) as i32);
    let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, y, l, ht, SWP_NOACTIVATE);
    SetWindowRgn(h, Some(region), false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retour_avant_le_regle() {
        let a = Alerte { cle: "x".into(), texte: "X.".into(), panne: false, page: 2 };
        let (mut f, t) = (File::default(), Instant::now());
        f.observer(&[a.clone()]);
        assert_eq!(f.suivant(t).map(|m| m.cle), Some("x".into()));
        f.observer(&[]);
        f.observer(&[a.clone()]); // revenu avant le « réglé »
        assert!(f.suivant(t).is_none());
        f.observer(&[]);
        assert_eq!(f.suivant(t).map(|m| m.cle), Some("ok:x".into()));
    }

    fn a(cle: &str, panne: bool) -> Alerte {
        Alerte { cle: cle.into(), texte: format!("{cle}."), panne, page: SUIVI }
    }

    #[test]
    fn un_message_par_probleme_puis_regle() {
        let mut f = File::default();
        let t = Instant::now();
        f.observer(&[a("x", false)]);
        assert_eq!(f.suivant(t).unwrap().cle, "x");
        f.observer(&[a("x", false)]);
        assert!(f.suivant(t).is_none());
        f.observer(&[]);
        assert_eq!(f.suivant(t).unwrap().cle, "ok:x");
    }

    #[test]
    fn trois_par_heure_sauf_panne() {
        let mut f = File::default();
        let t = Instant::now();
        f.observer(&[a("1", false), a("2", false), a("3", false), a("4", false), a("p", true)]);
        assert_eq!(f.suivant(t).unwrap().cle, "p");
        for _ in 0..3 {
            assert!(f.suivant(t).is_some());
        }
        assert!(f.suivant(t).is_none());
        assert_eq!(f.suivant(t + Duration::from_secs(3601)).unwrap().cle, "4");
    }

    #[test]
    fn heures_calmes_a_cheval_sur_minuit() {
        let c = Config::DEFAULT;
        assert!(heures_calmes(&c, 23) && heures_calmes(&c, 3));
        assert!(!heures_calmes(&c, 8) && !heures_calmes(&c, 12));
    }
}
